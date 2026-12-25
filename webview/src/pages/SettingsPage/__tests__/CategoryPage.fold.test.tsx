import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import type { SettingEntry, SettingsCategory } from '../catalog';

const hoisted = vi.hoisted(() => ({
  target: null as { id: string } | null,
  entries: [] as SettingEntry[],
  blurred: vi.fn(),
  scope: 'global',
  own: {} as Record<string, unknown>,
  harness: 'native',
  held: [] as string[],
  sandbox: false,
  setScope: vi.fn(),
  openEntry: vi.fn(),
}));

vi.mock('../catalog', () => ({
  availableEntries: (category?: string) => hoisted.entries.filter((entry) => !category || entry.category === category),
  categoryById: (id: string) => ({ id, label: `nav.${id}` }),
  labelOf: (entry: SettingEntry) => entry.id,
}));
vi.mock('../SettingsSearch', () => ({ useSettingsSearch: () => ({ target: hoisted.target, openEntry: hoisted.openEntry }) }));
vi.mock('@/contexts/SettingsContext', () => ({
  useSettingsOrNull: () => ({ setScope: hoisted.setScope, settings: { harness: hoisted.harness }, overrides: hoisted.held }),
  useSettings: () => ({ scope: hoisted.scope, settings: { harness: hoisted.harness, commandSandbox: hoisted.sandbox }, scopeSettings: hoisted.own }),
}));
vi.mock('../Model/useNativeProvider', () => ({ useNativeProvider: () => ({ data: { profiles: [], name: 'Shared example' } }) }));
vi.mock('@/contexts/ClaudeSettingsContext', () => ({ useClaudeSettingsOrNull: () => null, useClaudeSettings: () => ({ scope: 'global' }) }));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => null }));
// Which agents are installed is another suite's subject: here every agent is.
vi.mock('@/hooks/useHarnessStatuses', () => ({
  useOfferedAgents: () => ({
    offered: ['native', 'claude', 'opencode', 'deepseek'], statuses: [], installed: null,
    checking: false, error: false, refresh: vi.fn(),
  }),
}));

import { SettingKey } from '@/types/settings';
import { CategoryPage } from '../CategoryPage';
import { ADVANCED_OPEN_KEY, resetAdvancedFoldForTests } from '../common/advancedFoldStore';

const field = (label: string) => () => <input aria-label={label} onBlur={label === 'Deep A' ? hoisted.blurred : undefined} />;
const row = (id: string, category: string, extra: Partial<SettingEntry> = {}): SettingEntry => ({
  id, category: category as SettingEntry['category'], kind: 'row', keywords: '', component: field(id), ...extra,
});
const folded = { advanced: true, group: 'groups.advanced' } as const;

const ENTRIES: SettingEntry[] = [
  row('Plain A', 'chat', { group: 'groups.chat' }),
  row('Deep A', 'chat', folded),
  row('Plain B', 'chat', { group: 'groups.chat' }),
  row('Deep B', 'chat', folded),
  row('Native plain', 'model', { agent: 'native' }),
  row('Native deep 1', 'model', { agent: 'native', ...folded }),
  row('Native deep 2', 'model', { agent: 'native', ...folded }),
  row('Claude plain', 'model', { agent: 'claude' }),
  row('Claude deep 1', 'model', { agent: 'claude', ...folded }),
  row('Claude deep 2', 'model', { agent: 'claude', ...folded }),
  row('Plain only', 'appearance'),
];

const category = (id: string) => ({ id, route: `settings/${id}`, label: `nav.${id}`, section: 'agent', scoped: true }) as unknown as SettingsCategory;
const page = (id = 'chat') => <MemoryRouter><CategoryPage category={category(id)} /></MemoryRouter>;
const renderPage = (id = 'chat') => render(page(id));
const fold = () => screen.getByRole('button', { name: /^Advanced/ });
const stored = () => window.localStorage.getItem(ADVANCED_OPEN_KEY);

beforeEach(() => {
  hoisted.scope = 'global';
  hoisted.own = {};
  hoisted.harness = 'native';
  hoisted.held = [];
  hoisted.setScope.mockReset();
  hoisted.entries = ENTRIES;
  hoisted.target = null;
  hoisted.blurred.mockReset();
  window.localStorage.clear();
  resetAdvancedFoldForTests();
});
afterEach(cleanup);

describe('the Advanced box of a settings page', () => {
  it('is closed at first, under the other boxes, with its rows out of the page', () => {
    renderPage();
    expect(fold()).toHaveAttribute('aria-expanded', 'false');
    // How many it holds is part of the heading's name.
    expect(fold()).toHaveAccessibleName('Advanced 2 settings');
    expect(screen.getByLabelText('Plain A')).toBeInTheDocument();
    expect(screen.getByLabelText('Plain B')).toBeInTheDocument();
    expect(screen.queryByLabelText('Deep A')).toBeNull();
    expect(screen.queryByLabelText('Deep B')).toBeNull();
    // The plain rows keep their box together; the fold comes after it.
    const order = [screen.getByLabelText('Plain B'), fold()];
    expect(order[0].compareDocumentPosition(order[1]) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it('names what is inside while it is closed', () => {
    renderPage();
    expect(fold()).toHaveAccessibleDescription('Deep A · Deep B');
    fireEvent.click(fold());
    expect(screen.queryByText('Deep A · Deep B')).toBeNull();
    expect(fold()).not.toHaveAccessibleDescription();
  });

  it('opens and closes from its heading, which keeps the focus', () => {
    renderPage();
    fold().focus();
    fireEvent.click(fold());
    expect(fold()).toHaveAttribute('aria-expanded', 'true');
    expect(screen.getByLabelText('Deep A')).toBeInTheDocument();
    expect(document.getElementById(fold().getAttribute('aria-controls')!)).toContainElement(screen.getByLabelText('Deep B'));
    expect(document.activeElement).toBe(fold());
    fireEvent.click(fold());
    expect(fold()).toHaveAttribute('aria-expanded', 'false');
    expect(screen.queryByLabelText('Deep A')).toBeNull();
  });

  it('lets go of a field before closing, so the field saves on blur', () => {
    renderPage();
    fireEvent.click(fold());
    screen.getByLabelText('Deep A').focus();
    fireEvent.click(fold());
    expect(hoisted.blurred).toHaveBeenCalledTimes(1);
    expect(screen.queryByLabelText('Deep A')).toBeNull();
  });

  it('opens for a search result inside it and lands on the control, without remembering it', () => {
    hoisted.target = { id: 'Deep B' };
    renderPage();
    expect(fold()).toHaveAttribute('aria-expanded', 'true');
    expect(document.activeElement).toBe(screen.getByLabelText('Deep B'));
    expect(screen.getByLabelText('Deep B').closest('[data-setting-id]')?.className).toContain('workbench-setting-match');
    expect(stored()).toBeNull();
  });

  it('does not pull the page back to a result when the box is opened later', () => {
    hoisted.target = { id: 'Plain A' };
    renderPage();
    expect(document.activeElement).toBe(screen.getByLabelText('Plain A'));
    fold().focus();
    fireEvent.click(fold());
    expect(document.activeElement).toBe(fold());
  });

  it('takes the keyboard to a result once, not at every new drawing of its page', () => {
    hoisted.target = { id: 'Plain A' };
    renderPage().unmount();
    renderPage();
    expect(document.activeElement).not.toBe(screen.getByLabelText('Plain A'));
    cleanup();
    // Gone to again, it is a visit of its own.
    hoisted.target = { id: 'Plain A' };
    renderPage();
    expect(document.activeElement).toBe(screen.getByLabelText('Plain A'));
  });

  it('remembers what the user opened, also after the page is drawn again', () => {
    const first = renderPage();
    fireEvent.click(fold());
    expect(JSON.parse(stored()!)).toEqual(['chat']);
    first.unmount();
    resetAdvancedFoldForTests();

    renderPage();
    expect(fold()).toHaveAttribute('aria-expanded', 'true');
    fireEvent.click(fold());
    expect(JSON.parse(stored()!)).toEqual([]);
  });

  it('keeps one box per agent, opened and closed on its own', () => {
    renderPage('model');
    expect(fold()).toHaveAccessibleName('Advanced 2 settings');
    fireEvent.click(fold());
    expect(screen.getByLabelText('Native deep 1')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('tab', { name: 'Claude Code' }));
    expect(fold()).toHaveAttribute('aria-expanded', 'false');
    expect(screen.queryByLabelText('Claude deep 1')).toBeNull();
    expect(JSON.parse(stored()!)).toEqual(['model:native']);

    fireEvent.click(screen.getByRole('tab', { name: 'AI Bridge' }));
    expect(fold()).toHaveAttribute('aria-expanded', 'true');
  });

  it('draws no box where no row is folded', () => {
    renderPage('appearance');
    expect(screen.getByLabelText('Plain only')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Advanced/ })).toBeNull();
  });
});

describe('settings people look for on another page', () => {
  it('have a link at the foot of that page, with where they are, that opens them', () => {
    const wanted = row('Computer use', 'model', { soughtOn: ['chat'] });
    hoisted.entries = [row('Plain A', 'chat'), wanted];
    renderPage('chat');
    const related = screen.getByRole('navigation', { name: 'Related settings' });
    expect(related.textContent).toContain('Agents & models');
    fireEvent.click(within(related).getByRole('button', { name: 'Computer use' }));
    expect(hoisted.openEntry).toHaveBeenCalledWith(wanted);
    // It is a link, not a second copy of the setting.
    expect(screen.queryByLabelText('Computer use')).toBeNull();
  });

  it('are named nowhere else', () => {
    hoisted.entries = [row('Plain A', 'chat'), row('Computer use', 'model', { soughtOn: ['permissions'] })];
    renderPage('chat');
    expect(screen.queryByRole('navigation', { name: 'Related settings' })).toBeNull();
  });
});

describe('a row that means something only while another setting is on', () => {
  beforeEach(() => {
    hoisted.entries = [row('Sandbox', 'permissions'), row('Network', 'permissions', { shownWhile: 'commandSandbox' as SettingEntry['shownWhile'] })];
    hoisted.sandbox = false;
  });

  it('is on the page while that is on', () => {
    const page = renderPage('permissions');
    expect(screen.queryByLabelText('Network')).toBeNull();
    page.unmount();
    hoisted.sandbox = true;
    renderPage('permissions');
    expect(screen.getByLabelText('Network')).toBeInTheDocument();
  });

  it('goes by what is stored for all projects, and in a project by what holds there', () => {
    // The project on screen has it on; all projects have it off.
    hoisted.sandbox = true;
    hoisted.own = { commandSandbox: false };
    const page = renderPage('permissions');
    expect(screen.queryByLabelText('Network')).toBeNull();
    page.unmount();

    hoisted.scope = 'project';
    hoisted.own = {};
    hoisted.entries = hoisted.entries.map((entry) => ({ ...entry, scoped: true }));
    renderPage('permissions');
    expect(screen.getByLabelText('Network')).toBeInTheDocument();
  });

  it('is there for someone who came for it', () => {
    hoisted.target = { id: 'Network' };
    renderPage('permissions');
    expect(document.activeElement).toBe(screen.getByLabelText('Network'));
  });
});

describe('a settings page on "This project"', () => {
  const PROJECT: SettingEntry[] = [
    row('Per project', 'chat', { scoped: true }),
    row('Everywhere', 'chat'),
    row('External only', 'chat', { scoped: true, externalPerProject: true }),
    row('Deep per project', 'chat', { ...folded, scoped: true }),
    row('Deep everywhere', 'chat', folded),
    row('Global only', 'memory'),
    row('All of it', 'appearance', { scoped: true }),
    ...ENTRIES.filter((entry) => entry.category === 'model'),
    row('Claude per project', 'model', { agent: 'claude', scoped: true }),
  ];
  beforeEach(() => {
    hoisted.scope = 'project';
    hoisted.entries = PROJECT;
  });

  it('shows only what the project can have a value of its own for, and leads to the rest', () => {
    renderPage();
    expect(screen.getByLabelText('Per project')).toBeInTheDocument();
    expect(screen.queryByLabelText('Everywhere')).toBeNull();
    expect(fold()).toHaveAccessibleName('Advanced 1 setting');
    expect(screen.getByText('The other settings on this page apply to all projects.')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Edit in All projects' }));
    expect(hoisted.setScope).toHaveBeenCalledWith('global');
  });

  it('leaves out what only an external agent reads from a project while the project uses AI Bridge', () => {
    const page = renderPage();
    expect(screen.queryByLabelText('External only')).toBeNull();
    page.unmount();
    hoisted.harness = 'claude';
    renderPage();
    expect(screen.getByLabelText('External only')).toBeInTheDocument();
  });

  it('shows such a setting while the project holds a value of it, so the value can be given back', () => {
    hoisted.entries = [row('Left behind', 'chat', { scoped: true, externalPerProject: true, settingKey: SettingKey.WEB_TOOLS })];
    const page = renderPage();
    expect(screen.queryByLabelText('Left behind')).toBeNull();
    page.unmount();
    hoisted.held = ['webTools'];
    renderPage();
    expect(screen.getByLabelText('Left behind')).toBeInTheDocument();
  });

  it('says that nothing here is the project\'s own, and nothing where all of it is', () => {
    const page = renderPage('memory');
    expect(screen.queryByLabelText('Global only')).toBeNull();
    expect(screen.getByText('The settings here apply to all projects.')).toBeInTheDocument();
    page.unmount();
    renderPage('appearance');
    expect(screen.getByLabelText('All of it')).toBeInTheDocument();
    expect(screen.queryByTestId('all-projects-note')).toBeNull();
  });

  it('keeps a box of all projects as it was left while the project\'s own settings are looked at', () => {
    hoisted.scope = 'global';
    hoisted.entries = [row('Form', 'chat', { kind: 'panel' }), row('Per project', 'chat', { scoped: true })];
    const { rerender } = renderPage();
    const form = screen.getByLabelText('Form');
    fireEvent.change(form, { target: { value: 'half filled in' } });

    hoisted.scope = 'project';
    rerender(page());
    expect(form).not.toBeVisible();
    expect(screen.getByLabelText('Per project')).toBeVisible();

    hoisted.scope = 'global';
    rerender(page());
    expect(screen.getByLabelText('Form')).toBe(form);
    expect(form).toBeVisible();
    expect(form).toHaveValue('half filled in');
  });

  it('shows the shared profile of the built-in agent and the project\'s own rows of another one', () => {
    renderPage('model');
    expect(screen.queryByLabelText('Native plain')).toBeNull();
    expect(screen.getByText(/Shared example/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Edit in All projects' }));
    expect(hoisted.setScope).toHaveBeenCalledWith('global');

    fireEvent.click(screen.getByRole('tab', { name: 'Claude Code' }));
    expect(screen.getByLabelText('Claude per project')).toBeInTheDocument();
    expect(screen.queryByLabelText('Claude plain')).toBeNull();
    expect(screen.getByTestId('all-projects-note')).toBeInTheDocument();
  });
});
