import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import type { SettingEntry, SettingsCategory } from '../catalog';

const hoisted = vi.hoisted(() => ({
  target: null as { id: string } | null,
  entries: [] as SettingEntry[],
  blurred: vi.fn(),
  scope: 'global',
  setScope: vi.fn(),
}));

vi.mock('../catalog', () => ({
  availableEntries: (category: string) => hoisted.entries.filter((entry) => entry.category === category),
}));
vi.mock('../SettingsSearch', () => ({ useSettingsSearch: () => ({ target: hoisted.target }) }));
vi.mock('@/contexts/SettingsContext', () => ({
  useSettingsOrNull: () => ({ setScope: hoisted.setScope }),
  useSettings: () => ({ scope: hoisted.scope, settings: { harness: 'native' }, scopeSettings: {} }),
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
const renderPage = (id = 'chat') => render(<MemoryRouter><CategoryPage category={category(id)} /></MemoryRouter>);
const fold = () => screen.getByRole('button', { name: /^Advanced/ });
const stored = () => window.localStorage.getItem(ADVANCED_OPEN_KEY);

beforeEach(() => {
  hoisted.scope = 'global';
  hoisted.entries = ENTRIES;
  hoisted.target = null;
  hoisted.blurred.mockReset();
  window.localStorage.clear();
  resetAdvancedFoldForTests();
});
afterEach(cleanup);

describe('the Advanced box of a settings page', () => {
  it('shows the shared profile read-only and switches to global before editing', () => {
    hoisted.scope = 'project';
    renderPage('model');
    expect(screen.queryByLabelText('Native plain')).toBeNull();
    expect(screen.getByText(/Shared example/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Edit in All projects' }));
    expect(hoisted.setScope).toHaveBeenCalledWith('global');
  });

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
