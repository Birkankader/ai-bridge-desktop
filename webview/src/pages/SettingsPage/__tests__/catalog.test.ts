import { describe, expect, it } from 'vitest';
import type { ComponentType } from 'react';
import { i18n } from '@/i18n';
import { Route, ROUTE_META, SETTINGS_REDIRECTS } from '@/router';
import {
  SETTINGS_CATEGORIES,
  SETTINGS_ENTRIES,
  categoryById,
  categoryForRoute,
  findSettings,
  type SettingEntry,
} from '../catalog';
import { NativeConnectionTitle } from '../Model/NativeConnectionTitle';
import { SettingKey } from '@/types/settings';

const en = i18n.getFixedT('en', 'settings');
const tr = i18n.getFixedT('tr', 'settings');
const ids = (entries: SettingEntry[]) => entries.map((entry) => entry.id);
const entriesOf = (category: string) => SETTINGS_ENTRIES.filter((entry) => entry.category === category);

// Every row component in the category folders. The row layout itself and the
// building blocks several entries share are not settings of their own.
const rowModules = import.meta.glob('../*/*Row{,s}.tsx', { eager: true }) as Record<string, Record<string, unknown>>;
const SHARED_BUILDING_BLOCKS = new Set(['SettingRow', 'MessageColorRow', 'PathSettingRow', 'ModelListRow']);

describe('settings catalog', () => {
  it('does not find wake and update controls through the middle of kendiliğinden', () => {
    const matches = findSettings('dil', tr);
    expect(matches.some(entry => entry.category === 'appearance')).toBe(true);
    expect(matches.some(entry => entry.category === 'chat')).toBe(true);
    expect(matches.some(entry => ['system', 'about'].includes(entry.category))).toBe(false);
  });
  it('has the categories in order, each on its own route', () => {
    expect(SETTINGS_CATEGORIES.map((c) => c.id)).toEqual([
      'model', 'tools', 'chat', 'permissions', 'commands', 'memory', 'plugins', 'mcp',
      'shortcuts', 'appearance', 'editor', 'integrations', 'usage', 'voice', 'system', 'about',
    ]);
    // Two headings in the navigation: what the agent does first, then the app.
    expect(SETTINGS_CATEGORIES.filter((c) => c.section === 'agent').map((c) => c.id)).toEqual([
      'model', 'tools', 'chat', 'permissions', 'commands', 'memory', 'plugins', 'mcp',
    ]);
    expect(SETTINGS_CATEGORIES.findIndex((c) => c.section === 'app'))
      .toBe(SETTINGS_CATEGORIES.filter((c) => c.section === 'agent').length);
    expect(en('navSection.agent')).toBe('Agent');
    expect(en('navSection.app')).toBe('App');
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
    expect(categoryForRoute(Route.SETTINGS_ABOUT).id).toBe('about');
  });

  it('redirects every retired route to the page that now holds its rows', () => {
    // Each page's rows moved to a named page; old windows and links must land there.
    expect(SETTINGS_REDIRECTS[Route.SETTINGS_GENERAL]).toBe(Route.SETTINGS_MODEL);
    // Behaviour & permissions opened on its Permissions box; Chat and Permissions are pages again.
    expect(SETTINGS_REDIRECTS[Route.SETTINGS_BEHAVIOUR]).toBe(Route.SETTINGS_PERMISSIONS);
    expect(SETTINGS_REDIRECTS[Route.SETTINGS_CHAT]).toBeUndefined();
    expect(SETTINGS_REDIRECTS[Route.SETTINGS_PERMISSIONS]).toBeUndefined();
    expect(SETTINGS_REDIRECTS[Route.SETTINGS_NOTIFICATIONS]).toBe(Route.SETTINGS_CHAT);
    expect(SETTINGS_REDIRECTS[Route.SETTINGS_CLAUDE_CODE]).toBe(Route.SETTINGS_MODEL);
    expect(SETTINGS_REDIRECTS[Route.SETTINGS_AGENTS]).toBe(Route.SETTINGS_MODEL);
    expect(SETTINGS_REDIRECTS[Route.SETTINGS_ADVANCED]).toBe(Route.SETTINGS_ABOUT);
    const targets = new Set(SETTINGS_CATEGORIES.map((category) => category.route));
    for (const [from, to] of Object.entries(SETTINGS_REDIRECTS)) {
      expect(ROUTE_META[from as Route].path, from).toMatch(/^\/settings\//);
      expect(targets.has(to as Route), `${from} → ${to}`).toBe(true);
    }
  });

  it('gives every category at least one setting, every setting a known category and a unique id', () => {
    const categoryIds = new Set(SETTINGS_CATEGORIES.map((c) => c.id));
    for (const entry of SETTINGS_ENTRIES) expect(categoryIds.has(entry.category), entry.id).toBe(true);
    for (const id of categoryIds) expect(SETTINGS_ENTRIES.some((e) => e.category === id), id).toBe(true);
    const entryIds = ids(SETTINGS_ENTRIES);
    expect(new Set(entryIds).size).toBe(entryIds.length);
  });

  it('shows the scope tabs only on pages holding a per-project row', () => {
    for (const category of SETTINGS_CATEGORIES) {
      const hasScopedRow = entriesOf(category.id).some((entry) => entry.scoped === true);
      expect(category.scoped, category.id).toBe(hasScopedRow);
    }
    // The pages that edit only app-wide values keep the tabs away.
    expect(categoryById('mcp').scoped).toBe(false);
    expect(categoryById('about').scoped).toBe(false);
  });

  it('lists every row component, so nothing on a page is missing from search', () => {
    const listed = new Set<ComponentType>(SETTINGS_ENTRIES.map((entry) => entry.component));
    const rows = Object.values(rowModules).flatMap((module) =>
      Object.entries(module).filter(([name]) => /Rows?$/.test(name) && !SHARED_BUILDING_BLOCKS.has(name)));
    expect(rows.length).toBeGreaterThan(30);
    for (const [name, component] of rows) expect(listed.has(component as ComponentType), name).toBe(true);
  });

  it('orders the agents page: the default agent above the switch, then each agent on its own', () => {
    const ofAgent = (agent: string | undefined) => ids(entriesOf('model').filter((entry) => entry.agent === agent));
    expect(ofAgent(undefined)).toEqual(['harness']);
    expect(ofAgent('native')).toEqual([
      'native-profiles',
      'native-preset', 'native-protocol', 'native-endpoint', 'native-api-key', 'native-sign-in', 'native-model', 'native-test',
      'native-side-model', 'native-summary-model', 'native-embedding-model', 'native-transcription-model',
      'native-context-window', 'native-compact-at', 'native-image-input', 'native-reasoning-effort',
      'native-command-env', 'native-system-prompt', 'native-child-concurrency',
      'native-headers', 'native-extra-body', 'native-prompt-cache-key',
    ]);
    expect(ofAgent('claude')).toEqual([
      'claude-status',
      'default-model', 'sync-model', 'text-only-models', 'chat-completions-image-models',
      'cli-version', 'cli-path', 'claude-config-dir',
      'api-connection',
    ]);
    expect(ofAgent('opencode')).toEqual(['opencode-status']);
    expect(ofAgent('deepseek')).toEqual(['deepseek-status']);
    // Only that page has the switch: nothing elsewhere belongs to one agent.
    expect(SETTINGS_ENTRIES.filter((entry) => entry.agent && entry.category !== 'model')).toEqual([]);
    expect(en('cli.harness.defaultAgent')).toBe('Default agent for new chats');
    expect(en('native.connectionTitle')).toBe('AI Bridge connection');
    expect(en('native.connectionTitleNamed')).toBe('AI Bridge connection — active profile: {{profile}}');
    expect(en('native.capabilitiesTitle')).toBe('Model capabilities');
    // The execution and request-option boxes went into the Advanced box; their titles went with them.
    expect(i18n.exists('native.executionTitle', { lng: 'en', ns: 'settings' })).toBe(false);
    expect(i18n.exists('native.advancedTitle', { lng: 'en', ns: 'settings' })).toBe(false);
  });

  it('names the active profile in the connection box it heads', () => {
    // Every connection row edits the active profile; the box heading has to say so, and it can
    // only know the name at render time, so the box takes a title component instead of a key.
    const connection = entriesOf('model')
      .filter((entry) => entry.kind === 'row' && entry.group === 'native.connectionTitle');
    expect(connection.map((entry) => entry.id)).toEqual([
      'native-preset', 'native-protocol', 'native-endpoint', 'native-api-key', 'native-sign-in', 'native-model', 'native-test',
    ]);
    expect(connection.filter((entry) => entry.groupTitle)).toHaveLength(1);
    expect(connection.filter((entry) => entry.groupTitle)[0].groupTitle).toBe(NativeConnectionTitle);
  });

  it('keeps the models beside the main one in a box of their own, right under the connection', () => {
    // The rows as the page lays them out: the folded ones come after every box.
    const rows = entriesOf('model').filter((entry) => entry.kind === 'row' && !entry.advanced);
    const helpers = rows.filter((entry) => entry.group === 'native.helperModelsTitle');
    expect(ids(helpers)).toEqual(['native-side-model', 'native-transcription-model']);
    // One box: consecutive rows, described once, straight after the connection's last row.
    const first = rows.indexOf(helpers[0]);
    expect(rows.slice(first, first + helpers.length)).toEqual(helpers);
    expect(rows[first - 1].id).toBe('native-test');
    expect(helpers.filter((entry) => entry.groupDescription)).toHaveLength(1);
    expect(en('native.helperModelsTitle')).toBe('Helper models');
  });

  it('gives the tools, the memory and this computer a page each', () => {
    expect(ids(entriesOf('tools'))).toEqual(['defer-tools', 'web-search', 'native-formatter']);
    expect(ids(entriesOf('memory'))).toEqual(['memory']);
    expect(ids(entriesOf('system'))).toEqual(['start-with-system', 'keep-awake', 'keep-screen-awake', 'remote-access', 'aib-command', 'office', 'office-status', 'office-server']);
    // One box of rows each, so none takes a group of its own.
    expect(entriesOf('system').filter((entry) => entry.group)).toEqual([]);
    expect(ids(entriesOf('about'))).toEqual([
      'update-version', 'check-updates-on-start', 'auto-install-updates', 'update-channel', 'check-for-updates',
      'dev-tools', 'retained-tasks', 'environment', 'about-app', 'privacy',
    ]);
  });

  it('splits what was Behaviour & permissions into pages of one subject each', () => {
    expect(ids(entriesOf('chat'))).toEqual([
      'response-language', 'send-key', 'enter-while-running', 'file-checkpointing', 'respect-gitignore',
      'file-suggestion', 'chat-pagination', 'generate-chat-titles', 'prompt-suggestions',
      'idle-compaction', 'notification-sound',
    ]);
    expect(ids(entriesOf('permissions'))).toEqual([
      'default-mode', 'command-sandbox', 'full-access-network', 'read-deny',
      'computer-use', 'browser-bridge', 'computer-use-full-control', 'computer-use-low-effort', 'web-tools',
      'tool-approvals', 'permission-rules',
    ]);
    expect(ids(entriesOf('commands'))).toEqual(['commands', 'skills', 'agents', 'teams']);
    expect(ids(entriesOf('plugins'))).toEqual(['plugins', 'hooks']);
    expect(ids(entriesOf('shortcuts'))).toEqual(['shortcuts']);
    // A panel brings its own box, so only the rows take a group.
    const rowGroups = (category: string) => new Set(entriesOf(category)
      .filter((entry) => entry.kind === 'row')
      .map((entry) => entry.group));
    expect(rowGroups('chat')).toEqual(new Set(['groups.chat', 'groups.notifications', 'groups.advanced']));
    expect(rowGroups('permissions')).toEqual(new Set(['groups.permissions', 'groups.agentTools']));
    // Skills, agents and teams are three ways to a page of their own: rows of one box, not three boxes.
    expect(rowGroups('commands')).toEqual(new Set(['groups.library']));
    expect(ids(entriesOf('commands').filter((entry) => entry.kind === 'row'))).toEqual(['skills', 'agents', 'teams']);
  });

  it('keeps what the built-in agent spent and is doing on a page of its own, for every agent', () => {
    expect(ids(entriesOf('usage'))).toEqual(['native-usage', 'native-monitor']);
    expect(entriesOf('usage').filter((entry) => entry.agent)).toEqual([]);
  });

  it('keeps low resource mode on the appearance page, under Theme and text', () => {
    expect(ids(entriesOf('appearance'))).toContain('low-resource');
    expect(entriesOf('appearance').find((entry) => entry.id === 'low-resource')?.group).toBe('groups.theme');
    expect(entriesOf('about').map((entry) => entry.id)).not.toContain('low-resource');
  });

  it('folds the rows for experts into one Advanced box per page and agent, never a panel or a permission', () => {
    const folded = SETTINGS_ENTRIES.filter((entry) => entry.advanced);
    expect(ids(folded).sort()).toEqual([
      'chat-completions-image-models', 'chat-pagination', 'claude-config-dir', 'file-suggestion', 'line-spacing',
      'native-child-concurrency', 'native-command-env', 'native-compact-at', 'native-embedding-model',
      'native-extra-body', 'native-headers', 'native-prompt-cache-key', 'native-summary-model',
      'navigator-color', 'text-only-models', 'user-message-color',
    ]);
    for (const entry of folded) {
      expect(entry.kind, entry.id).toBe('row');
      expect(entry.group, entry.id).toBe('groups.advanced');
    }
    // The box is only for folded rows, and only the folded rows are in it.
    expect(SETTINGS_ENTRIES.filter((entry) => entry.group === 'groups.advanced' && !entry.advanced)).toEqual([]);
    expect(folded.filter((entry) => entry.category === 'permissions')).toEqual([]);
    // A box holds two rows or more: no page, and no agent of a page, folds a single one.
    const perBox = new Map<string, number>();
    for (const entry of folded) {
      const box = entry.agent ? `${entry.category}:${entry.agent}` : entry.category;
      perBox.set(box, (perBox.get(box) ?? 0) + 1);
    }
    for (const [box, count] of perBox) expect(count, box).toBeGreaterThan(1);
    // What a new user sets first stays in sight.
    for (const id of ['native-endpoint', 'native-api-key', 'native-model', 'native-test', 'native-protocol', 'native-sign-in',
      'native-context-window', 'native-image-input', 'native-reasoning-effort', 'native-side-model', 'native-system-prompt', 'cli-path']) {
      expect(SETTINGS_ENTRIES.find((entry) => entry.id === id)?.advanced, id).toBeUndefined();
    }
    expect(en('groups.advanced')).toBe('Advanced');
    expect(tr('groups.advanced')).toBe('Gelişmiş');
    expect(en('groups.advancedCount', { count: 1 })).toBe('1 setting');
    expect(en('groups.advancedCount', { count: 8 })).toBe('8 settings');
    expect(tr('groups.advancedCount', { count: 8 })).toBe('8 ayar');
  });

  it('prints in the Ledger margin only a key the row\'s own file writes, one row a key', () => {
    const sources = import.meta.glob('../*/*Row{,s}.tsx', { query: '?raw', import: 'default', eager: true }) as Record<string, string>;
    const keyed = SETTINGS_ENTRIES.filter((entry) => entry.settingKey);
    expect(keyed.length).toBeGreaterThan(40);
    expect(new Set(keyed.map((entry) => entry.settingKey)).size).toBe(keyed.length);
    for (const entry of keyed) {
      expect(entry.kind, entry.id).toBe('row');
      const path = Object.keys(rowModules).find((file) => Object.values(rowModules[file]).includes(entry.component));
      expect(path, entry.id).toBeDefined();
      const member = Object.entries(SettingKey).find(([, value]) => value === entry.settingKey)?.[0];
      // An app setting by its enum member; a key of Claude's settings.json by its own name.
      const named = member ? `SettingKey.${member}` : `'${String(entry.settingKey).split('.').pop()}'`;
      expect(sources[path!], `${entry.id} writes ${entry.settingKey}`).toContain(named);
    }
  });

  it('names every label, description and group with a key that exists in English', () => {
    for (const entry of SETTINGS_ENTRIES) {
      expect(entry.label ?? entry.literalLabel, entry.id).toBeTruthy();
      for (const key of [entry.label, entry.description, entry.group, entry.groupDescription]) {
        if (key) expect(i18n.exists(key, { lng: 'en', ns: 'settings' }), `${entry.id}: ${key}`).toBe(true);
      }
    }
  });
});

describe('findSettings', () => {
  const find = (query: string, t = en) => ids(findSettings(query, t, SETTINGS_ENTRIES));
  const pageOf = (id: string) => categoryById(SETTINGS_ENTRIES.find((entry) => entry.id === id)!.category);

  it('finds the rows the old nine-entry list could not', () => {
    expect(find('devtools')).toEqual(['dev-tools']);
    expect(find('terminal')).toContain('terminal-app');
    expect(find('sound')).toContain('notification-sound');
    expect(find('bypass')).toContain('default-mode');
    expect(find('gitignore')).toContain('respect-gitignore');
    expect(find('kilit')).toContain('keep-screen-awake');
    expect(find('screensaver')).toContain('keep-screen-awake');
    expect(find('CLAUDE_CONFIG_DIR')).toEqual(['claude-config-dir']);
    expect(find('fileSuggestion')).toEqual(['file-suggestion']);
    expect(find('mcp')).toContain('mcp-servers');
    expect(find('prefix')).toContain('permission-rules');
    expect(find('önek', tr)).toContain('permission-rules');
    expect(find('command rule')).toContain('permission-rules');
  });

  it('finds each row on the page that now holds it', () => {
    expect(pageOf('default-mode').id).toBe('permissions');
    expect(pageOf('notification-sound').id).toBe('chat');
    expect(pageOf('hooks').id).toBe('plugins');
    expect(pageOf('skills').id).toBe('commands');
    expect(pageOf('native-monitor').id).toBe('usage');
    expect(pageOf('open-files-with').id).toBe('editor');
    expect(pageOf('default-model').id).toBe('model');
    expect(pageOf('cli-version').id).toBe('model');
    expect(pageOf('low-resource').id).toBe('appearance');
    expect(pageOf('harness').id).toBe('model');
    expect(pageOf('web-search').id).toBe('tools');
    expect(pageOf('native-formatter').id).toBe('tools');
    expect(pageOf('memory').id).toBe('memory');
    expect(pageOf('remote-access').id).toBe('system');
    expect(pageOf('keep-awake').id).toBe('system');
    expect(pageOf('keep-screen-awake').id).toBe('system');
    expect(pageOf('aib-command').id).toBe('system');
  });

  it('puts the setting named after the query first', () => {
    // "model" names the AI Bridge model row in the connection section; the
    // Claude Code default is found by its own two words.
    expect(find('model')[0]).toBe('native-model');
    expect(find('default model')[0]).toBe('default-model');
    expect(find('ram')[0]).toBe('low-resource');
  });

  it('matches Turkish and English words whichever language is on screen', () => {
    expect(find('bellek', en)).toContain('low-resource');
    expect(find('low resource', tr)[0]).toBe('low-resource');
    expect(find('tema', tr)[0]).toBe('theme');
    expect(find('theme', tr)[0]).toBe('theme');
    expect(find('izin', tr)).toContain('default-mode');
  });

  it('finds an agent\'s settings by the agent\'s name, whichever agent is on screen', () => {
    expect(find('claude code version')).toContain('cli-version');
    expect(find('opencode')).toContain('opencode-status');
    expect(find('provider anthropic')).toContain('native-preset');
  });

  it('matches the page and box a setting sits on', () => {
    expect(find('diff view')[0]).toBe('diff-auto-open');
    expect(find('değişiklik görünümü', tr)).toEqual(['diff-auto-open']);
    expect(find('debugging')).toEqual(['dev-tools']);
    expect(find('hata ayıklama', tr)).toEqual(['dev-tools']);
    expect(find('permissions')).toContain('default-mode');
  });

  it('finds a folded row like any other, and finds the Advanced box by its name', () => {
    expect(find('extraBody')).toContain('native-extra-body');
    expect(find('compactAt')).toContain('native-compact-at');
    // The box's name in the language on screen, and in English whichever language that is.
    const folded = ids(SETTINGS_ENTRIES.filter((entry) => entry.advanced));
    expect(find('gelişmiş', tr)).toEqual(expect.arrayContaining(folded));
    expect(find('advanced', tr)).toEqual(expect.arrayContaining(folded));
    expect(find('advanced')).toEqual(expect.arrayContaining(folded));
  });

  it('ignores case and Turkish diacritics, and needs every word', () => {
    expect(find('YOĞUNLUK')).toEqual(['density']);
    expect(find('yogunluk')).toEqual(['density']);
    expect(find('ram izin')).toEqual([]);
    expect(find('   ')).toEqual([]);
  });
});
