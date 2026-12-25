import { describe, expect, it } from 'vitest';
import { SETTINGS_CATEGORIES, SETTINGS_ENTRIES } from '../catalog';

/**
 * Settings grew into a wall more than once, one reasonable row at a time, until people could not find
 * what they came for. These are the sizes at which a page can still be read at a glance. When a new
 * setting makes one of these fail, give the app a better default, let an existing row take one more
 * choice, or mark an expert's row `advanced`. Do not raise the number for a row.
 */
const PAGES = 14;
const ROWS_IN_SIGHT = 13;
const PANELS = 3;

/** The rows and panels somebody sees at once: a page, or one agent's part of it. */
const views = new Map<string, { rows: string[]; panels: string[] }>();
for (const entry of SETTINGS_ENTRIES) {
  const view = entry.agent ? `${entry.category}, ${entry.agent}` : entry.category;
  if (!views.has(view)) views.set(view, { rows: [], panels: [] });
  if (entry.kind === 'panel') views.get(view)!.panels.push(entry.id);
  else if (!entry.advanced) views.get(view)!.rows.push(entry.id);
}

describe('the size of the settings', () => {
  it('stays a list of pages that is read without scrolling', () => {
    expect(SETTINGS_CATEGORIES.length).toBeLessThanOrEqual(PAGES);
  });

  it.each([...views])('stays a page that is read at a glance: %s', (_, { rows, panels }) => {
    expect(rows.length, rows.join(', ')).toBeLessThanOrEqual(ROWS_IN_SIGHT);
    expect(panels.length, panels.join(', ')).toBeLessThanOrEqual(PANELS);
  });

  it('gives every setting other words to be found by, so that search does not need its name', () => {
    const few = SETTINGS_ENTRIES.filter((entry) => new Set(entry.keywords.split(/\s+/)).size < 5).map((entry) => entry.id);
    expect(few).toEqual([]);
  });
});
