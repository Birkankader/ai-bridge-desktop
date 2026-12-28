import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { Dialog } from '@/components/Dialog';
import { Route } from '@/router';
import { i18n } from '@/i18n';
import { SETTINGS_CATEGORIES } from '@/pages/SettingsPage/catalog';
import { TOGGLE_COMMAND_PALETTE_EVENT } from '../../railState';
import { filterPalette, fuzzyScore } from '../fuzzy';

const mocks = vi.hoisted(() => ({
  run: vi.fn(),
  reloadCommands: vi.fn(),
  commandAction: vi.fn(),
  disabledAction: vi.fn(),
  openSettingsAt: vi.fn(),
  openTeams: vi.fn(),
  togglePanel: vi.fn(),
  requestChatExport: vi.fn(),
  rewind: vi.fn(),
  switchSession: vi.fn(),
  setInputMode: vi.fn(),
  loadAllSessions: vi.fn(),
  hasMoreSessions: false,
  currentSessionId: 'open-chat' as string | null,
}));

vi.mock('@/commandPalette/CommandPaletteProvider', () => ({
  useCommandPaletteRegistry: () => ({
    keyboardRegistry: { run: mocks.run },
    reloadCommands: mocks.reloadCommands,
    sections: [{
      id: 'customCommands',
      items: [
        { id: 'custom-command-review', type: 'command', label: '/review', description: 'Review the staged diff', action: mocks.commandAction },
        { id: 'custom-command-off', type: 'command', label: '/off', description: '', disabled: true, action: mocks.disabledAction },
      ],
    }],
  }),
}));
vi.mock('@/contexts/SessionContext', () => ({
  useSessionContext: () => ({
    sessions: [
      { id: 'open-chat', title: 'The chat on screen' },
      { id: 'chat-1', title: 'Fix the parser' },
      ...Array.from({ length: 12 }, (_, index) => ({ id: `old-${index}`, title: `Old conversation ${index}` })),
    ],
    switchSession: mocks.switchSession,
    currentSessionId: mocks.currentSessionId,
    availableModes: ['default', 'plan'],
    inputMode: 'default',
    setInputMode: mocks.setInputMode,
    hasMoreSessions: mocks.hasMoreSessions,
    loadAllSessions: mocks.loadAllSessions,
  }),
}));
const teams = vi.hoisted(() => ({
  send: vi.fn(),
  block: null as null | 'noProject' | 'notBuiltIn',
  start: vi.fn(),
  error: vi.fn(),
}));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContextOrNull: () => ({ send: teams.send }) }));
const mail = vi.hoisted(() => ({ view: null as null | { supported: boolean } }));
vi.mock('@/pages/MailPage/useMail', () => ({ useMail: () => mail }));
const chatTasks = vi.hoisted(() => ({ isNative: false, openPanel: vi.fn() }));
vi.mock('@/contexts/NativeTasksContext', () => ({ useNativeTasks: () => ({ isNative: chatTasks.isNative }) }));
vi.mock('@/contexts/WorkflowStateContext', () => ({ useWorkflowStateOrNull: () => ({ openPanel: chatTasks.openPanel }) }));
vi.mock('@/hooks/useStartTeamChat', () => ({ useStartTeamChat: () => ({ block: teams.block, start: teams.start }) }));
vi.mock('react-hot-toast', () => ({ default: { error: teams.error } }));
vi.mock('@/utils/openSettingsAt', () => ({ openSettingsAt: mocks.openSettingsAt }));
vi.mock('@/utils/openTeams', () => ({ openTeams: mocks.openTeams }));
vi.mock('@/pages/ChatPage/SessionHeader/MoreMenu', () => ({
  chatMenuItems: () => [
    { id: 'panel-terminal', label: 'Terminal', keywords: 'shell uçbirim', meta: 'Ctrl+`', checked: false, onSelect: () => mocks.togglePanel('terminal') },
    { id: 'separator', separator: true },
    { id: 'caption', caption: 'This chat' },
    { id: 'checkpoints', label: 'File checkpoints', disabled: true, onSelect: mocks.rewind },
    { id: 'export-markdown', label: 'Export as Markdown', keywords: 'save kaydet', onSelect: mocks.requestChatExport },
  ],
}));

import { ShellPalette } from '../ShellPalette';

const toggle = () => act(() => {
  window.dispatchEvent(new CustomEvent(TOGGLE_COMMAND_PALETTE_EVENT));
});
const box = () => screen.getByRole('combobox');
const options = () => screen.queryAllByRole('option').map(row => row.textContent ?? '');
const optionIds = () => screen.queryAllByRole('option').map(row => row.id.replace('shell-palette-', ''));

function open(path = '/sessions/new') {
  render(<MemoryRouter initialEntries={[path]}><ShellPalette /></MemoryRouter>);
  toggle();
}

function pick(query: string, label: string) {
  fireEvent.change(box(), { target: { value: query } });
  fireEvent.click(screen.getAllByRole('option').find(row => row.textContent?.includes(label))!);
}

beforeEach(() => {
  Object.values(mocks).forEach(value => {
    if (typeof value === 'function') (value as ReturnType<typeof vi.fn>).mockReset();
  });
  mocks.hasMoreSessions = false;
  mocks.currentSessionId = 'open-chat';
  chatTasks.isNative = false;
  chatTasks.openPanel.mockReset();
  teams.block = null;
  teams.start.mockReset();
  teams.error.mockReset();
  teams.send.mockReset();
  teams.send.mockResolvedValue({ templates: [{ id: 't1', name: 'GIS review', description: '', agents: [], createdAt: null, updatedAt: null }] });
});

describe('fuzzy matching', () => {
  it('finds letters in order, ignoring case and accents, and refuses letters out of order', () => {
    expect(fuzzyScore('nwin', 'New window')).not.toBeNull();
    expect(fuzzyScore('NEW', 'new window')).not.toBeNull();
    expect(fuzzyScore('gorunum', 'Görünüm')).not.toBeNull();
    expect(fuzzyScore('sıfırla', 'SIFIRLA')).not.toBeNull();
    expect(fuzzyScore('od', 'New window')).toBeNull();
    expect(fuzzyScore('new xyz', 'New window')).toBeNull();
    expect(fuzzyScore('win new', 'New window')).not.toBeNull();
  });

  it('puts a prefix before a word start, a word start before the middle of a word, and those before scattered letters', () => {
    const scoreOf = (text: string) => fuzzyScore('term', text)!;
    expect(scoreOf('Terminal')).toBeGreaterThan(scoreOf('Open terminal'));
    expect(scoreOf('Open terminal')).toBeGreaterThan(scoreOf('Determine'));
    expect(scoreOf('Determine')).toBeGreaterThan(scoreOf('Tell every remote machine'));
  });

  it('keeps the given order among equals, hides search-only items until asked, and ranks a keyword under a label', () => {
    const items = [
      { label: 'alpha' },
      { label: 'hidden', searchOnly: true },
      { label: 'other', keywords: 'alpha' },
    ];
    expect(filterPalette(items, '').items.map(item => item.label)).toEqual(['alpha', 'other']);
    expect(filterPalette(items, 'alpha').items.map(item => item.label)).toEqual(['alpha', 'other']);
    expect(filterPalette(items, 'hidden').items.map(item => item.label)).toEqual(['hidden']);
  });

  it('finds scattered letters in a name, never in a description, where any few letters are in order somewhere', () => {
    const items = [{ label: 'New window', description: 'Opens one more' }, { label: '/lazy', description: 'a yearly task, big or small' }];
    expect(filterPalette(items, 'nwin').items.map(item => item.label)).toEqual(['New window']);
    expect(filterPalette(items, 'yazı boyutu').items).toEqual([]);
  });
});

describe('what a query finds in the palette', () => {
  const labels = (items: Parameters<typeof filterPalette>[0], query: string) => filterPalette(items, query).items.map(item => item.label);

  it('takes a word with a slip in it before letters strewn over other names', () => {
    const items = [{ label: 'Tell every remote machine in one line' }, { label: 'Terminal' }];
    expect(labels(items, 'terminl')).toEqual(['Terminal']);
    expect(filterPalette(items, 'terminl').close).toBe(true);
    expect(labels(items, 'tmol')).toEqual(['Tell every remote machine in one line']);
  });

  it('lists strewn letters of a row on screen before those of a row that waits for a query', () => {
    expect(labels([{ label: 'Now winding', searchOnly: true }, { label: 'New window' }], 'nwin')).toEqual(['New window', 'Now winding']);
  });

  it('finds a row by its name in another language', () => {
    expect(labels([{ label: 'Look', keywords: 'renk' }, { label: 'Font size', otherNames: ['Yazı boyutu'] }], 'yazı boyutu')).toEqual(['Font size']);
  });

  it('counts the first letters of a word as less than the word', () => {
    // "Privacy" is not all about "pr"; the board, listed first, stays first.
    expect(labels([{ label: 'Jira & PRs' }, { label: 'Privacy' }], 'pr')).toEqual(['Jira & PRs', 'Privacy']);
  });
});

describe('the command palette', () => {
  it('finds a page and a setting by their names in the other language', async () => {
    open('/');
    fireEvent.change(box(), { target: { value: 'ajanlar ve modeller' } });
    await waitFor(() => expect(optionIds()[0]).toBe('settings-model'));
    fireEvent.change(box(), { target: { value: 'düşük kaynak modu' } });
    await waitFor(() => expect(optionIds()[0]).toBe('setting-low-resource'));
  });

  it('is one row for a page and the setting that has its name, found by the words of both', async () => {
    open('/');
    fireEvent.change(box(), { target: { value: 'font size' } });
    // The settings are there from here on.
    await screen.findByRole('option', { name: /^Font size/ });
    fireEvent.change(box(), { target: { value: 'memory' } });
    expect(options().filter(text => /^Memory/.test(text))).toHaveLength(1);
    fireEvent.change(box(), { target: { value: 'hatırla' } });
    expect(optionIds()).toContain('settings-memory');
  });

  it('says how a search went outside the list, which holds only its rows', () => {
    open('/');
    expect(within(screen.getByRole('listbox')).queryByRole('status')).toBeNull();
    expect(screen.getByRole('status')).toBeEmptyDOMElement();
  });

  it('has a Teams entry that is there with no project, is found by team, and opens the Teams page', () => {
    open('/');
    expect(options().some(text => text.startsWith('Teams'))).toBe(true);
    pick('team', 'Teams');
    expect(mocks.openTeams).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole('combobox')).toBeNull();
  });

  it('has Subagents, New subagent and Skills with no project, each opening its tab of the same area', () => {
    open('/');
    pick('agents', 'Subagents');
    expect(mocks.openTeams).toHaveBeenLastCalledWith({ tab: 'agents' });
    toggle();
    pick('new agent', 'New subagent');
    expect(mocks.openTeams).toHaveBeenLastCalledWith({ tab: 'agents', newAgent: true });
    toggle();
    pick('skills', 'Skills');
    expect(mocks.openTeams).toHaveBeenLastCalledWith({ tab: 'skills' });
    toggle();
    pick('new skill', 'New skill');
    expect(mocks.openTeams).toHaveBeenLastCalledWith({ tab: 'skills', newSkill: true });
    expect(screen.queryByRole('combobox')).toBeNull();
  });

  it('finds New skill by SKILL.md and by the Turkish word', () => {
    open('/');
    pick('SKILL.md', 'New skill');
    expect(mocks.openTeams).toHaveBeenLastCalledWith({ tab: 'skills', newSkill: true });
    toggle();
    pick('beceri', 'New skill');
    expect(mocks.openTeams).toHaveBeenLastCalledWith({ tab: 'skills', newSkill: true });
  });

  it.each(['pr', 'inceleme', 'review', 'sprint', 'worklog', 'pano'])('finds the board by "%s"', (word) => {
    open('/');
    fireEvent.change(box(), { target: { value: word } });
    expect(optionIds()).toContain('board');
  });

  it('offers Background tasks only in a chat that has no task board for them', () => {
    open();
    pick('background tasks', 'Background tasks');
    expect(chatTasks.openPanel).toHaveBeenCalledTimes(1);
    cleanup();
    chatTasks.isNative = true;
    open();
    expect(optionIds()).toContain('panel-task-board');
    expect(optionIds()).not.toContain('background-tasks');
  });

  it('lists a team as "Start a chat with team <name>" and starts a chat with it', async () => {
    open('/');
    const row = await screen.findByRole('option', { name: /Start a chat with team GIS review/ });
    expect(teams.send).toHaveBeenCalledWith('GET_NATIVE_TEAM_TEMPLATES', {});
    fireEvent.click(row);
    expect(teams.start).toHaveBeenCalledWith(expect.objectContaining({ id: 't1', name: 'GIS review' }));
    expect(screen.queryByRole('combobox')).toBeNull();
  });

  it('says why a team cannot start a chat instead of starting one', async () => {
    teams.block = 'noProject';
    open('/');
    fireEvent.click(await screen.findByRole('option', { name: /Start a chat with team GIS review/ }));
    expect(teams.start).not.toHaveBeenCalled();
    expect(teams.error).toHaveBeenCalledWith('Open a project first.');
    cleanup();
    teams.error.mockReset();
    teams.block = 'notBuiltIn';
    open('/');
    fireEvent.click(await screen.findByRole('option', { name: /Start a chat with team GIS review/ }));
    expect(teams.error).toHaveBeenCalledWith(expect.stringContaining('Teams work in built-in chats'));
  });

  it('opens on its key, closes on it again, and stays shut over another dialog', () => {
    render(<MemoryRouter><ShellPalette /></MemoryRouter>);
    expect(screen.queryByRole('combobox')).toBeNull();
    toggle();
    expect(box()).toHaveFocus();
    expect(mocks.reloadCommands).toHaveBeenCalledTimes(1);
    toggle();
    expect(screen.queryByRole('combobox')).toBeNull();
  });

  it('does not open over a dialog that has the keyboard', () => {
    render(<MemoryRouter><Dialog label="other" onClose={() => undefined}><button>inside</button></Dialog><ShellPalette /></MemoryRouter>);
    toggle();
    expect(screen.queryByRole('combobox')).toBeNull();
  });

  it('runs the existing bindings, and closes first', () => {
    open();
    mocks.run.mockImplementation(() => {
      expect(screen.queryByRole('combobox')).toBeNull();
    });
    pick('new chat', 'New chat');
    expect(mocks.run).toHaveBeenCalledWith('new-chat');
    toggle();
    pick('new window', 'New window');
    expect(mocks.run).toHaveBeenLastCalledWith('new-tab');
    toggle();
    pick('search chats', 'Search chats');
    expect(mocks.run).toHaveBeenLastCalledWith('search-sessions');
    toggle();
    pick('sidebar', 'Show or hide the sidebar');
    expect(mocks.run).toHaveBeenLastCalledWith('toggle-sidebar');
  });

  it('opens a settings page, a bottom panel, a mode and the export', async () => {
    open();
    // The page that is named for it comes first, then the setting itself.
    fireEvent.change(box(), { target: { value: 'mcp' } });
    const setting = await screen.findByRole('option', { name: /^MCP servers/ });
    expect(optionIds().slice(0, 2)).toEqual(['settings-tools', 'setting-mcp-servers']);
    fireEvent.click(setting);
    expect(mocks.openSettingsAt).toHaveBeenCalledWith(Route.SETTINGS_TOOLS, { agent: undefined, settingId: 'mcp-servers' });
    toggle();
    pick('terminal', 'Terminal');
    expect(mocks.togglePanel).toHaveBeenCalledWith('terminal');
    toggle();
    pick('plan', 'Plan mode');
    expect(mocks.setInputMode).toHaveBeenCalledWith('plan');
    toggle();
    pick('kaydet', 'Export');
    expect(mocks.requestChatExport).toHaveBeenCalled();
  });

  it('offers what the ⋮ menu of the chat offers, without the rows that wait for something', () => {
    open();
    expect(optionIds()).toEqual(expect.arrayContaining(['menu-panel-terminal', 'menu-export-markdown']));
    expect(optionIds()).not.toContain('menu-checkpoints');
  });

  it('does not offer the mode already on', () => {
    open();
    expect(optionIds()).toContain('mode-plan');
    expect(optionIds()).not.toContain('mode-default');
  });

  it('finds a single setting by everyday words and opens its page at that setting', async () => {
    open();
    expect(optionIds().some(id => id.startsWith('setting-'))).toBe(false);
    fireEvent.change(box(), { target: { value: 'yazıyı büyüt' } });
    fireEvent.click(await screen.findByRole('option', { name: /Font size/ }));
    expect(mocks.openSettingsAt).toHaveBeenCalledWith(Route.SETTINGS_APPEARANCE, { agent: undefined, settingId: 'font-size' });
    cleanup();
    open('/');
    fireEvent.change(box(), { target: { value: 'api key' } });
    fireEvent.click(await screen.findByRole('option', { name: /^API key/ }));
    expect(mocks.openSettingsAt).toHaveBeenLastCalledWith(Route.SETTINGS_MODEL, { agent: 'native', settingId: 'native-api-key' });
  });

  it('says whose a setting is when two agents have one of that name', async () => {
    open();
    fireEvent.change(box(), { target: { value: 'default model' } });
    await screen.findAllByRole('option', { name: /^Default model/ });
    const shown = options().filter(text => text.startsWith('Default model')).join();
    expect(shown).toContain('Agents & models › AI Bridge');
    expect(shown).toContain('Agents & models › Claude Code');
  });

  it('says that what it lists is only near when nothing has all the words', () => {
    open();
    fireEvent.change(box(), { target: { value: 'export qqqqq' } });
    expect(screen.getByRole('status')).toHaveTextContent('No exact match.');
    expect(optionIds()).toContain('menu-export-markdown');
    fireEvent.change(box(), { target: { value: 'qqqqq' } });
    expect(optionIds()).toEqual([]);
    expect(screen.getByRole('status')).toHaveTextContent('No match');
  });

  it('runs a command of the user, leaves out a disabled one, and finds it by its description', () => {
    open();
    fireEvent.change(box(), { target: { value: '/off' } });
    expect(options().join()).not.toContain('/off');
    pick('staged', '/review');
    expect(mocks.commandAction).toHaveBeenCalledTimes(1);
  });

  it('switches to a chat by its title, reaching the old ones only by typing, and never lists the one on screen', () => {
    open();
    expect(options().join()).toContain('Fix the parser');
    expect(options().join()).not.toContain('Old conversation 11');
    fireEvent.change(box(), { target: { value: 'chat on screen' } });
    expect(options().join()).not.toContain('The chat on screen');
    pick('conversation 11', 'Old conversation 11');
    expect(mocks.switchSession).toHaveBeenCalledWith('old-11');
  });

  it('lists the chats used last with nothing typed, before the settings, and cuts nothing off the end', () => {
    open();
    const ids = optionIds();
    expect(ids.filter(id => id.startsWith('chat-'))).toHaveLength(10);
    expect(ids.indexOf('chat-chat-1')).toBeGreaterThan(ids.indexOf('new-chat'));
    expect(ids.indexOf('chat-chat-1')).toBeLessThan(ids.findIndex(id => id.startsWith('settings-')));
    // The last thing of the longest list is still there.
    expect(ids[ids.length - 1]).toBe('command-custom-command-review');
    // A query is answered in the order of its matches, and no longer than its first fifty.
    fireEvent.change(box(), { target: { value: 'e' } });
    expect(optionIds().length).toBeLessThanOrEqual(50);
  });

  it('loads the unpaged chats once, on the first query', () => {
    mocks.hasMoreSessions = true;
    open();
    expect(mocks.loadAllSessions).not.toHaveBeenCalled();
    fireEvent.change(box(), { target: { value: 'a' } });
    fireEvent.change(box(), { target: { value: 'ab' } });
    expect(mocks.loadAllSessions).toHaveBeenCalledTimes(1);
  });

  it('offers every settings page', () => {
    const en = i18n.getFixedT('en', 'settings');
    for (const category of SETTINGS_CATEGORIES) {
      open();
      pick(en(category.label), en(category.label));
      expect(mocks.openSettingsAt).toHaveBeenLastCalledWith(category.route);
      cleanup();
    }
  });

  it('on a settings page offers nothing that needs the chat page', () => {
    open('/settings/model');
    for (const word of ['', 'terminal', 'plan', 'export', 'review']) {
      fireEvent.change(box(), { target: { value: word } });
      expect(optionIds().filter(id => /^(menu|mode|command)-/.test(id))).toEqual([]);
    }
    pick('appearance', 'Appearance');
    expect(mocks.openSettingsAt).toHaveBeenCalledWith(Route.SETTINGS_APPEARANCE);
  });

  it('moves with the arrow keys, wraps, and Enter runs the row marked', () => {
    open();
    fireEvent.change(box(), { target: { value: 'new' } });
    const count = screen.getAllByRole('option').length;
    expect(screen.getAllByRole('option')[0]).toHaveAttribute('aria-selected', 'true');
    fireEvent.keyDown(box(), { key: 'ArrowUp' });
    expect(screen.getAllByRole('option')[count - 1]).toHaveAttribute('aria-selected', 'true');
    fireEvent.keyDown(box(), { key: 'ArrowDown' });
    expect(box().getAttribute('aria-activedescendant')).toBe(screen.getAllByRole('option')[0].id);
    fireEvent.keyDown(box(), { key: 'Enter' });
    expect(screen.queryByRole('combobox')).toBeNull();
    expect(mocks.run).toHaveBeenCalledWith('new-chat');
  });

  it('lists the mail only where an Outlook can be read', async () => {
    await i18n.loadNamespaces('mail');
    const listed = () => {
      open();
      fireEvent.change(box(), { target: { value: 'outlook' } });
      const rows = screen.queryAllByRole('option').map(row => row.textContent ?? '');
      cleanup();
      return rows.some(row => row.includes('Open the mail summaries'));
    };
    expect(listed()).toBe(false);
    mail.view = { supported: true };
    try { expect(listed()).toBe(true); } finally { mail.view = null; }
  });

  it('Escape closes without running anything', () => {
    open();
    fireEvent.keyDown(box(), { key: 'Escape' });
    expect(screen.queryByRole('combobox')).toBeNull();
    expect(mocks.run).not.toHaveBeenCalled();
  });

});
