import { describe, expect, it } from 'vitest';
import { Route } from '@/router';
import { SETTINGS_ENTRIES, categoryById } from '../catalog';

// A row moves to another page more easily than the buttons elsewhere that lead to it. The page itself
// goes on to the right one when a link is out of date; here no link in the app is.
const sources = import.meta.glob('/src/**/*.{ts,tsx}', { query: '?raw', import: 'default', eager: true }) as Record<string, string>;
const LINK = /Route\.(SETTINGS_[A-Z_]+),\s*(?:\{[^{}]*)?settingId:\s*'([^']+)'/g;

describe('a link to a setting', () => {
  const links = Object.entries(sources)
    .filter(([path]) => !path.includes('/__tests__/'))
    .flatMap(([path, text]) => [...text.matchAll(LINK)].map(([, route, id]) => ({ where: `${path}: ${id}`, route, id })));

  it('names a setting that exists, and the page it is on', () => {
    expect(links.length).toBeGreaterThan(10);
    for (const { where, route, id } of links) {
      const entry = SETTINGS_ENTRIES.find((candidate) => candidate.id === id);
      expect(entry, where).toBeDefined();
      expect(Route[route as keyof typeof Route], where).toBe(categoryById(entry!.category).route);
    }
  });
});
