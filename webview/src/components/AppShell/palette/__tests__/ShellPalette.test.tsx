import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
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
vi.mock('@/hooks/useStartTeamChat', () => ({ useStartTeamChat: () => ({ block: teams.block, start: teams.start }) }));
vi.mock('react-hot-toast', () => ({ default: { error: teams.error } }));
vi.mock('@/utils/openSettingsAt', () => ({ openSettingsAt: mocks.openSettingsAt }));
vi.mock('@/utils/openTeams', () => ({ openTeams: mocks.openTeams }));
vi.mock('@/pages/ChatPage/panels/panelState', () => ({ togglePanel: mocks.togglePanel }));
vi.mock('@/pages/ChatPage/exportChat', () => ({ requestChatExport: mocks.requestChatExport }));

import { ShellPalette } from '../ShellPalette';

const toggle = () => act(() => {
  window.dispatchEvent(new CustomEvent(TOGGLE_COMMAND_PALETTE_EVENT));
});
const box = () => screen.getByRole('combobox');
const options = () => screen.queryAllByRole('option').map(row => row.textContent ?? '');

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
    expect(filterPalette(items, '').map(item => item.label)).toEqual(['alpha', 'other']);
    expect(filterPalette(items, 'alpha').map(item => item.label)).toEqual(['alpha', 'other']);
    expect(filterPalette(items, 'hidden').map(item => item.label)).toEqual(['hidden']);
  });
});

describe('the command palette', () => {
  it('has a Teams entry that is there with no project, is found by team, and opens the Teams page', () => {
    open('/');
    expect(options().some(text => text.startsWith('Teams'))).toBe(true);
    pick('team', 'Teams');
    expect(mocks.openTeams).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole('combobox')).toBeNull();
  });

  it('has Agents, New agent and Skills with no project, each opening its tab of the same area', () => {
    open('/');
    pick('agents', 'Agents');
    expect(mocks.openTeams).toHaveBeenLastCalledWith({ tab: 'agents' });
    toggle();
    pick('new agent', 'New agent');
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
    pick('session rail', 'session rail');
    expect(mocks.run).toHaveBeenLastCalledWith('toggle-sidebar');
  });

  it('opens a settings page, a bottom panel, a mode and the export', () => {
    open();
    pick('mcp', 'MCP servers');
    expect(mocks.openSettingsAt).toHaveBeenCalledWith(Route.SETTINGS_MCP);
    toggle();
    pick('terminal', 'Terminal');
    expect(mocks.togglePanel).toHaveBeenCalledWith('terminal');
    toggle();
    pick('plan', 'Plan mode');
    expect(mocks.setInputMode).toHaveBeenCalledWith('plan');
    toggle();
    pick('export', 'Export');
    expect(mocks.requestChatExport).toHaveBeenCalled();
  });

  it('does not offer the mode already on, and no export before a chat exists', () => {
    mocks.currentSessionId = null;
    open();
    fireEvent.change(box(), { target: { value: 'mode' } });
    expect(options().join()).toContain('Plan mode');
    expect(options().join()).not.toContain('Default');
    fireEvent.change(box(), { target: { value: 'export' } });
    expect(options().join()).not.toContain('Export');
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
    fireEvent.change(box(), { target: { value: 'on screen' } });
    expect(screen.queryAllByRole('option')).toHaveLength(0);
    expect(screen.getByRole('status')).toHaveTextContent('No match');
    pick('conversation 11', 'Old conversation 11');
    expect(mocks.switchSession).toHaveBeenCalledWith('old-11');
  });

  it('loads the unpaged chats once, on the first query', () => {
    mocks.hasMoreSessions = true;
    open();
    expect(mocks.loadAllSessions).not.toHaveBeenCalled();
    fireEvent.change(box(), { target: { value: 'a' } });
    fireEvent.change(box(), { target: { value: 'ab' } });
    expect(mocks.loadAllSessions).toHaveBeenCalledTimes(1);
  });

  it('offers every settings page of the catalog, so its own list cannot fall behind', () => {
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
    for (const word of ['terminal', 'plan', 'export', 'review']) {
      fireEvent.change(box(), { target: { value: word } });
      expect(screen.queryAllByRole('option').map(row => row.textContent).join()).not.toMatch(/Terminal|Plan mode|Export|\/review/);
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

  it('Escape closes without running anything', () => {
    open();
    fireEvent.keyDown(box(), { key: 'Escape' });
    expect(screen.queryByRole('combobox')).toBeNull();
    expect(mocks.run).not.toHaveBeenCalled();
  });

});
