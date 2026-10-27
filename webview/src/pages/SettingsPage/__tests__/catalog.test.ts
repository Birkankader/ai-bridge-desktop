import { describe, expect, it } from 'vitest';
import type { ComponentType } from 'react';
import { i18n } from '@/i18n';
import { Route, ROUTE_META } from '@/router';
import {
  SETTINGS_CATEGORIES,
  SETTINGS_ENTRIES,
  categoryForRoute,
  findSettings,
  type SettingEntry,
} from '../catalog';

const en = i18n.getFixedT('en', 'settings');
const tr = i18n.getFixedT('tr', 'settings');
const ids = (entries: SettingEntry[]) => entries.map((entry) => entry.id);

// Every row component in the category folders. The row layout itself and the
// building blocks several entries share are not settings of their own.
const rowModules = import.meta.glob('../*/*Row{,s}.tsx', { eager: true }) as Record<string, Record<string, unknown>>;
const SHARED_BUILDING_BLOCKS = new Set(['SettingRow', 'MessageColorRow', 'PathSettingRow', 'ModelListRow']);

describe('settings catalog', () => {
  it('has the ten categories in order, each on its own route', () => {
    expect(SETTINGS_CATEGORIES.map((c) => c.id)).toEqual([
      'model', 'chat', 'permissions', 'editor', 'appearance',
      'mcp', 'notifications', 'claudeCode', 'advanced', 'about',
    ]);
    const routes = SETTINGS_CATEGORIES.map((c) => c.route);
    expect(new Set(routes).size).toBe(routes.length);
    for (const category of SETTINGS_CATEGORIES) {
      expect(ROUTE_META[category.route].path).toMatch(/^\/settings\/[a-z-]+$/);
      expect(en(category.label), category.label).not.toBe(category.label);
    }
  });

  it('lands every "open settings" entry point and unknown URLs on the first category', () => {
    expect(categoryForRoute(Route.SETTINGS_GENERAL).id).toBe('model');
    expect(categoryForRoute(Route.SETTINGS).id).toBe('model');
    expect(categoryForRoute(Route.NEW_SESSION).id).toBe('model');
    expect(categoryForRoute(Route.SETTINGS_CLAUDE_CODE).id).toBe('claudeCode');
  });

  it('gives every category at least one setting, every setting a known category and a unique id', () => {
    const categoryIds = new Set(SETTINGS_CATEGORIES.map((c) => c.id));
    for (const entry of SETTINGS_ENTRIES) expect(categoryIds.has(entry.category), entry.id).toBe(true);
    for (const id of categoryIds) expect(SETTINGS_ENTRIES.some((e) => e.category === id), id).toBe(true);
    const entryIds = ids(SETTINGS_ENTRIES);
    expect(new Set(entryIds).size).toBe(entryIds.length);
  });

  it('lists every row component, so nothing on a page is missing from search', () => {
    const listed = new Set<ComponentType>(SETTINGS_ENTRIES.map((entry) => entry.component));
    const rows = Object.values(rowModules).flatMap((module) =>
      Object.entries(module).filter(([name]) => /Rows?$/.test(name) && !SHARED_BUILDING_BLOCKS.has(name)));
    expect(rows.length).toBeGreaterThan(30);
    for (const [name, component] of rows) expect(listed.has(component as ComponentType), name).toBe(true);
  });

  it('names every label, description and group with a key that exists in English', () => {
    for (const entry of SETTINGS_ENTRIES) {
      expect(entry.label ?? entry.literalLabel, entry.id).toBeTruthy();
      for (const key of [entry.label, entry.description, entry.group]) {
        if (key) expect(i18n.exists(key, { lng: 'en', ns: 'settings' }), `${entry.id}: ${key}`).toBe(true);
      }
    }
  });
});

describe('findSettings', () => {
  const find = (query: string, t = en) => ids(findSettings(query, t, SETTINGS_ENTRIES));

  it('finds the rows the old nine-entry list could not', () => {
    expect(find('devtools')).toEqual(['dev-tools']);
    expect(find('terminal')).toContain('terminal-app');
    expect(find('sound')).toContain('notification-sound');
    expect(find('bypass')).toContain('disable-bypass');
    expect(find('gitignore')).toContain('respect-gitignore');
    expect(find('CLAUDE_CONFIG_DIR')).toEqual(['claude-config-dir']);
    expect(find('fileSuggestion')).toEqual(['file-suggestion']);
    expect(find('mcp')).toContain('mcp-servers');
  });

  it('puts the setting named after the query first', () => {
    expect(find('model')[0]).toBe('default-model');
    expect(find('ram')[0]).toBe('low-resource');
  });

  it('matches Turkish and English words whichever language is on screen', () => {
    expect(find('bellek', en)).toContain('low-resource');
    expect(find('low resource', tr)[0]).toBe('low-resource');
    expect(find('tema', tr)[0]).toBe('theme');
    expect(find('theme', tr)[0]).toBe('theme');
  });

  it('matches the page and box a setting sits on', () => {
    // Ranked by how well each label matches, so compare as sets.
    const diffView = new Set(['diff-auto-open', 'diff-surface', 'diff-presentation']);
    expect(new Set(find('diff view').slice(0, 3))).toEqual(diffView);
    expect(new Set(find('değişiklik görünümü', tr))).toEqual(diffView);
    expect(find('debugging')).toEqual(['dev-tools']);
    expect(find('hata ayıklama', tr)).toEqual(['dev-tools']);
  });

  it('ignores case and Turkish diacritics, and needs every word', () => {
    expect(find('YOĞUNLUK')).toEqual(['density']);
    expect(find('yogunluk')).toEqual(['density']);
    expect(find('ram izin')).toEqual([]);
    expect(find('   ')).toEqual([]);
  });
});
