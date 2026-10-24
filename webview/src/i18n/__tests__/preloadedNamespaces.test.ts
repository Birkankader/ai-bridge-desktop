import { describe, it, expect } from 'vitest';
import { preloadedNamespaces } from '../config';

/**
 * A new out-of-React lookup in a namespace nobody loads shows a raw key in
 * production while every test still passes (the test setup preloads every
 * catalog).
 *
 * `i18n.t('ns:key')` outside a component only works when `ns` was loaded by
 * init. This scans the non-test sources that are not under `pages/` (a page
 * loads its own namespaces through `useTranslation` when it renders) and fails
 * on a namespace init does not preload, unless it is on the short allowlist of
 * lookups that only run while the chat page is open.
 */
const sources = import.meta.glob(
  ['../../**/*.{ts,tsx}', '!../../**/__tests__/**', '!../../**/*.test.*', '!../../pages/**'],
  { query: '?raw', import: 'default', eager: true },
) as Record<string, string>;

const NAMESPACE_CALL = /\bi18n\.t\(\s*[`'"]([A-Za-z][\w-]*):/g;

/** Glob keys are relative to this file (and normalised); map them back to `src/…` paths. */
function sourcePath(key: string): string {
  const parts = ['src', 'i18n', '__tests__'];
  for (const segment of key.split('/')) {
    if (segment === '..') parts.pop();
    else if (segment !== '.') parts.push(segment);
  }
  return parts.join('/');
}

/** Comments describe lookups too (this very file's subject); only code counts. */
function withoutComments(source: string): string {
  return source.replace(/\/\*[\s\S]*?\*\//g, '').replace(/(^|\s)\/\/.*$/gm, '$1');
}

/** Namespaces read by `i18n.t('<ns>:…')`, per file (paths relative to `webview/`). */
function outOfReactLookups(): Map<string, Set<string>> {
  const found = new Map<string, Set<string>>();
  for (const [path, source] of Object.entries(sources)) {
    const file = sourcePath(path);
    for (const match of withoutComments(source).matchAll(NAMESPACE_CALL)) {
      if (!found.has(file)) found.set(file, new Set());
      found.get(file)!.add(match[1]);
    }
  }
  return found;
}

/** Lookups whose namespace is loaded by ChatPage, because they only run in a conversation. */
const LOADED_BY_CHAT_PAGE = [
  'src/commandPalette/sections/quickRequests/items.ts -> chat',
  'src/hooks/useAutoResume/useAutoResume.ts -> chat',
];

describe('namespaces read outside React are preloaded', () => {
  // The list init is configured with, not `i18n.options.ns`: the test setup adds every
  // catalog with addResourceBundle, which appends each namespace to that list.
  const preloaded = new Set<string>(preloadedNamespaces);

  it('finds the lookups it is meant to guard (the scan is not vacuous)', () => {
    const found = outOfReactLookups();
    expect([...(found.get('src/permissions/specs.ts') ?? [])]).toEqual(['permissions']);
    expect(found.get('src/notifications/templates.ts')).toEqual(new Set(['notifications']));
    expect([...found.keys()].some((file) => file.startsWith('src/pages/'))).toBe(false);
  });

  it('only reads namespaces that init loads, apart from the chat-page allowlist', () => {
    const unloaded: string[] = [];
    for (const [file, namespaces] of outOfReactLookups()) {
      for (const ns of namespaces) {
        if (!preloaded.has(ns)) unloaded.push(`${file} -> ${ns}`);
      }
    }
    expect(unloaded.sort()).toEqual(LOADED_BY_CHAT_PAGE);
  });
});
