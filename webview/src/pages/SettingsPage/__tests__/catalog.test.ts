import { describe, expect, it } from 'vitest';
import type { ComponentType } from 'react';
import { i18n } from '@/i18n';
import { Route, ROUTE_META, SETTINGS_REDIRECTS, SETTINGS_REDIRECT_SETTING } from '@/router';
import {
  SETTINGS_CATEGORIES,
  SETTINGS_ENTRIES,
  categoryById,
  categoryForRoute,
  searchSettings,
  type SettingEntry,
} from '../catalog';
import { NativeConnectionTitle } from '../Model/NativeConnectionTitle';
import { CapabilitiesTitle, HelperModelsTitle } from '../Model/ProfileBoxTitle';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';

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
    const matches = searchSettings('dil', tr).items;
    expect(matches.some(entry => entry.category === 'appearance')).toBe(true);
    expect(matches.some(entry => entry.category === 'chat')).toBe(true);
    expect(matches.some(entry => ['system', 'about'].includes(entry.category))).toBe(false);
  });
  it('has the categories in order, each on its own route', () => {
    expect(SETTINGS_CATEGORIES.map((c) => c.id)).toEqual([
      'model', 'permissions', 'chat', 'tools', 'commands', 'plugins', 'memory', 'usage',
      'appearance', 'shortcuts', 'voice', 'integrations', 'system', 'about',
    ]);
    // Two headings in the navigation: what the agent does first, then the app.
    expect(SETTINGS_CATEGORIES.filter((c) => c.section === 'agent').map((c) => c.id)).toEqual([
      'model', 'permissions', 'chat', 'tools', 'commands', 'plugins', 'memory', 'usage',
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
    expect(SETTINGS_REDIRECTS[Route.SETTINGS_MCP]).toBe(Route.SETTINGS_TOOLS);
    expect(SETTINGS_REDIRECTS[Route.SETTINGS_EDITOR]).toBe(Route.SETTINGS_SYSTEM);
    // The MCP page was about one thing, which is not the first of the page that has it now: aim at it.
    // Claude Code's is behind the agent switch.
    expect(SETTINGS_REDIRECT_SETTING).toEqual({ [Route.SETTINGS_MCP]: 'mcp-servers', [Route.SETTINGS_CLAUDE_CODE]: 'claude-status' });
    expect(SETTINGS_ENTRIES.find((entry) => entry.id === 'claude-status')?.agent).toBe('claude');
    for (const [from, setting] of Object.entries(SETTINGS_REDIRECT_SETTING)) {
      const entry = SETTINGS_ENTRIES.find((candidate) => candidate.id === setting);
      expect(entry && categoryById(entry.category).route, setting).toBe(SETTINGS_REDIRECTS[from as Route]);
    }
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
    expect(categoryById('memory').scoped).toBe(false);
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
      'native-preset', 'native-protocol', 'native-endpoint', 'native-api-key', 'native-model', 'native-test', 'native-sign-in',
      'native-side-model', 'native-summary-model', 'native-embedding-model', 'native-transcription-model',
      'native-context-window', 'native-compact-at', 'native-image-input', 'native-reasoning-effort',
      'native-command-env', 'native-system-prompt', 'native-child-concurrency',
      'native-headers', 'native-extra-body', 'native-prompt-cache-key',
    ]);
    expect(ofAgent('claude')).toEqual([
      'claude-status',
      'default-model', 'sync-model', 'text-only-models', 'chat-completions-image-models',
      'cli-version', 'cli-path', 'terminal-app', 'claude-config-dir', 'file-checkpointing', 'respect-gitignore',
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

  it('names the profile in the connection box it heads', () => {
    // Every connection row edits one profile; the box heading has to say which, and it can only
    // know the name at render time, so the box takes a title component instead of a key.
    const connection = entriesOf('model')
      .filter((entry) => entry.kind === 'row' && entry.group === 'native.connectionTitle');
    expect(connection.map((entry) => entry.id)).toEqual([
      'native-preset', 'native-protocol', 'native-endpoint', 'native-api-key', 'native-model', 'native-test', 'native-sign-in',
    ]);
    expect(connection.filter((entry) => entry.groupTitle)).toHaveLength(1);
    expect(connection.filter((entry) => entry.groupTitle)[0].groupTitle).toBe(NativeConnectionTitle);
    // The two boxes under it hold the same profile's rows, and say so while it is not the active one.
    const heads = (group: string) => entriesOf('model').find((entry) => entry.group === group)?.groupTitle;
    expect(heads('native.helperModelsTitle')).toBe(HelperModelsTitle);
    expect(heads('native.capabilitiesTitle')).toBe(CapabilitiesTitle);
  });

  it('keeps the models beside the main one in a box of their own, right under the connection', () => {
    // The rows as the page lays them out: the folded ones come after every box.
    const rows = entriesOf('model').filter((entry) => entry.kind === 'row' && !entry.advanced);
    const helpers = rows.filter((entry) => entry.group === 'native.helperModelsTitle');
    expect(ids(helpers)).toEqual(['native-side-model', 'native-transcription-model']);
    // One box: consecutive rows, described once, straight after the connection's last row.
    const first = rows.indexOf(helpers[0]);
    expect(rows.slice(first, first + helpers.length)).toEqual(helpers);
    expect(rows[first - 1].id).toBe('native-sign-in');
    expect(helpers.filter((entry) => entry.groupDescription)).toHaveLength(1);
    expect(en('native.helperModelsTitle')).toBe('Helper models');
  });

  it('gives the tools, the memory, the servers of a team and this computer a page each', () => {
    // What the agent can use: MCP servers, the web, the browser, the formatter.
    expect(ids(entriesOf('tools'))).toEqual([
      'mcp-servers', 'web-search', 'browser-bridge', 'native-formatter', 'defer-tools', 'web-tools',
    ]);
    expect(ids(entriesOf('memory'))).toEqual(['memory']);
    expect(ids(entriesOf('integrations'))).toEqual(['jira-connection', 'bitbucket-connection', 'confluence-connection', 'office', 'office-status', 'office-server']);
    // The office's rows have a titled box, the server's address last.
    expect(ids(entriesOf('integrations').filter((entry) => entry.group))).toEqual(['office', 'office-status', 'office-server']);
    // Computer use is here and not with the tools: readers looked for it under the word computer.
    expect(ids(entriesOf('system'))).toEqual([
      'start-with-system', 'keep-awake', 'keep-screen-awake', 'open-files-with',
      'computer-use', 'computer-use-full-control', 'computer-use-low-effort', 'remote-access', 'aib-command', 'retained-tasks',
    ]);
    expect(ids(entriesOf('system').filter((entry) => entry.shownWhile))).toEqual(['computer-use-full-control', 'computer-use-low-effort']);
    expect(ids(entriesOf('about'))).toEqual([
      'check-for-updates', 'check-updates-on-start', 'auto-install-updates', 'update-channel',
      'dev-tools', 'environment', 'about-app', 'privacy',
    ]);
  });

  it('keeps to one subject a page, where readers who saw only the names of the pages looked for it', () => {
    expect(ids(entriesOf('chat'))).toEqual([
      'response-language', 'send-key', 'enter-while-running', 'notification-sound', 'concurrent-chats',
      'generate-chat-titles', 'prompt-suggestions', 'idle-compaction',
      'ledger-view', 'message-navigator', 'auto-scroll', 'file-suggestion', 'chat-pagination',
    ]);
    expect(ids(entriesOf('permissions'))).toEqual([
      'command-sandbox', 'full-access-network', 'read-deny', 'default-mode', 'diff-auto-open',
      'tool-approvals', 'app-checks', 'permission-rules',
    ]);
    expect(ids(entriesOf('commands'))).toEqual(['commands', 'agents', 'skills', 'teams']);
    expect(ids(entriesOf('plugins'))).toEqual(['plugins', 'hooks']);
    expect(ids(entriesOf('shortcuts'))).toEqual(['shortcuts']);
    // A panel brings its own box, so only the rows take a group. A page's first box has no title:
    // the page's own name stands right above it.
    const rowGroups = (category: string) => new Set(entriesOf(category)
      .filter((entry) => entry.kind === 'row')
      .map((entry) => entry.group));
    expect(rowGroups('chat')).toEqual(new Set([undefined, 'groups.chatView', 'groups.advanced']));
    expect(rowGroups('permissions')).toEqual(new Set([undefined]));
    expect(rowGroups('tools')).toEqual(new Set([undefined, 'groups.advanced']));
    expect(rowGroups('system')).toEqual(new Set([undefined, 'groups.computerUse']));
    // Skills, agents and teams are three ways to a page of their own: rows of one box, not three boxes.
    expect(rowGroups('commands')).toEqual(new Set(['groups.library']));
    expect(ids(entriesOf('commands').filter((entry) => entry.kind === 'row'))).toEqual(['agents', 'skills', 'teams']);
  });

  it('never gives a box the name of its page', () => {
    for (const entry of SETTINGS_ENTRIES) {
      if (!entry.group) continue;
      for (const t of [en, tr]) expect(t(entry.group), entry.id).not.toBe(t(categoryById(entry.category).label));
    }
  });

  it('links a setting from the pages people look for it on, a few links a page and never from its own', () => {
    const links = new Map<string, string[]>();
    for (const entry of SETTINGS_ENTRIES) {
      for (const page of entry.soughtOn ?? []) {
        expect(page, entry.id).not.toBe(entry.category);
        links.set(page, [...(links.get(page) ?? []), entry.id]);
      }
    }
    expect(links.get('permissions')).toContain('computer-use');
    expect(links.get('chat')).toContain('default-mode');
    for (const [page, found] of links) expect(found.length, page).toBeLessThanOrEqual(4);
  });

  it('keeps what the built-in agent spent and is doing on a page of its own, for every agent', () => {
    expect(ids(entriesOf('usage'))).toEqual(['native-usage', 'native-monitor']);
    expect(entriesOf('usage').filter((entry) => entry.agent)).toEqual([]);
  });

  it('keeps to Appearance what changes the whole app, and its colours and spacing folded', () => {
    const inBox = (group: string | undefined) => ids(entriesOf('appearance').filter((entry) => entry.group === group));
    // Low resource mode with the first ones: it also stills the Office room and every pulse in the app.
    expect(inBox(undefined)).toEqual(['ui-language', 'auto-text-language', 'theme', 'font-size', 'density', 'low-resource', 'soft-wrap']);
    expect(inBox('groups.advanced')).toEqual(['line-spacing', 'user-message-color', 'navigator-color']);
    // One after another in the list, or the page would draw a box twice.
    expect(ids(entriesOf('appearance'))).toEqual([...inBox(undefined), ...inBox('groups.advanced')]);
    expect(entriesOf('about').map((entry) => entry.id)).not.toContain('low-resource');
  });

  it('folds the rows for experts into one Advanced box per page and agent, never a panel or a permission', () => {
    const folded = SETTINGS_ENTRIES.filter((entry) => entry.advanced);
    expect(ids(folded).sort()).toEqual([
      'auto-scroll', 'chat-completions-image-models', 'chat-pagination', 'check-updates-on-start', 'claude-config-dir',
      'defer-tools', 'dev-tools', 'environment', 'file-checkpointing', 'file-suggestion', 'line-spacing',
      'native-child-concurrency', 'native-command-env', 'native-compact-at', 'native-embedding-model',
      'native-extra-body', 'native-headers', 'native-prompt-cache-key', 'native-summary-model',
      'navigator-color', 'respect-gitignore', 'text-only-models', 'update-channel', 'user-message-color',
      'voice-clap', 'voice-confirm', 'voice-cost', 'voice-display', 'voice-instructions', 'voice-live-model', 'voice-mark-colour',
      'voice-mark-size', 'voice-mouse', 'voice-pace', 'voice-place', 'voice-profile', 'voice-resume', 'voice-skin',
      'voice-token-limit', 'voice-wake-word', 'web-tools',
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

  it('has a default to fill in for a description that names it', () => {
    // The search shows a row without its control in two cases, and then it fills the text in itself.
    const naming = SETTINGS_ENTRIES.filter((entry) => entry.description && en(entry.description).includes('{{'));
    expect(naming.length).toBeGreaterThan(0);
    for (const entry of naming) {
      expect(en(entry.description!).match(/\{\{.*?\}\}/g), entry.id).toEqual(['{{value}}']);
      expect((DEFAULT_SETTINGS as unknown as Record<string, unknown>)[entry.settingKey ?? ''], entry.id).toBeDefined();
    }
  });
});

describe('searchSettings', () => {
  const find = (query: string, t = en) => ids(searchSettings(query, t, SETTINGS_ENTRIES).items);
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
    expect(find('.env', tr)).toContain('read-deny');
  });

  it('finds each row on the page that now holds it', () => {
    expect(pageOf('default-mode').id).toBe('permissions');
    expect(pageOf('notification-sound').id).toBe('chat');
    expect(pageOf('hooks').id).toBe('plugins');
    expect(pageOf('skills').id).toBe('commands');
    expect(pageOf('native-monitor').id).toBe('usage');
    expect(pageOf('open-files-with').id).toBe('system');
    expect(pageOf('mcp-servers').id).toBe('tools');
    expect(pageOf('office').id).toBe('integrations');
    expect(pageOf('terminal-app').id).toBe('model');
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
    // The built-in agent's model before Claude Code's, which has the same name; the results name the agent.
    expect(find('model')[0]).toBe('native-model');
    expect(find('default model').slice(0, 2)).toEqual(['native-model', 'default-model']);
    expect(find('varsayılan model', tr).slice(0, 2)).toEqual(['native-model', 'default-model']);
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
    expect(find('değişiklik görünümü', tr)[0]).toBe('diff-auto-open');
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

  it('ignores case and Turkish diacritics', () => {
    expect(find('YOĞUNLUK')[0]).toBe('density');
    expect(find('yogunluk')[0]).toBe('density');
    expect(find('   ')).toEqual([]);
  });

  it('offers the nearest settings when none has every word, and says that they are only near', () => {
    expect(searchSettings('ram', en, SETTINGS_ENTRIES).close).toBe(false);
    const near = searchSettings('ram izin', en, SETTINGS_ENTRIES);
    expect(near.close).toBe(true);
    expect(ids(near.items)).toEqual(expect.arrayContaining(['low-resource', 'default-mode']));
    expect(searchSettings('qqqq', en, SETTINGS_ENTRIES)).toEqual({ items: [], close: true });
  });
});
