import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { AgentTabs } from '../AgentTabs';
import type { SettingEntry } from '../catalog';

const hoisted = vi.hoisted(() => ({
  settings: {} as Record<string, unknown>,
  target: null as { id: string } | null,
}));

vi.mock('@/contexts/SettingsContext', () => ({
  useSettings: () => ({ settings: hoisted.settings, scopeSettings: {} }),
}));
vi.mock('../SettingsSearch', () => ({ useSettingsSearch: () => ({ target: hoisted.target }) }));

const entry = (id: string, agent: SettingEntry['agent']): SettingEntry => ({
  id, agent, category: 'model', kind: 'row', keywords: '', component: () => null,
});
const ENTRIES = [entry('native-row', 'native'), entry('claude-row', 'claude')];

const tree = (state?: unknown) => (
  <MemoryRouter initialEntries={[{ pathname: '/settings/model', state }]}>
    <AgentTabs entries={ENTRIES}>
      {(shown) => <ul>{shown.map((item) => <li key={item.id}>{item.id}</li>)}</ul>}
    </AgentTabs>
  </MemoryRouter>
);
const pressed = () => screen.getAllByRole('button').filter((button) => button.getAttribute('aria-pressed') === 'true').map((button) => button.textContent);

beforeEach(() => {
  hoisted.settings = { harness: 'native' };
  hoisted.target = null;
});

describe('AgentTabs', () => {
  it('opens on the agent new chats use and shows only its entries', () => {
    render(tree());
    expect(pressed()).toEqual(['AI Bridge']);
    expect(screen.getByText('native-row')).toBeInTheDocument();
    expect(screen.queryByText('claude-row')).toBeNull();
  });

  it('switches what is on screen without changing the default', () => {
    render(tree());
    fireEvent.click(screen.getByRole('button', { name: 'Claude Code' }));
    expect(pressed()).toEqual(['Claude Code']);
    expect(screen.getByText('claude-row')).toBeInTheDocument();
    expect(hoisted.settings.harness).toBe('native');
  });

  it('follows the default agent when it changes', () => {
    const { rerender } = render(tree());
    fireEvent.click(screen.getByRole('button', { name: 'OpenCode' }));
    hoisted.settings = { harness: 'claude' };
    rerender(tree());
    expect(pressed()).toEqual(['Claude Code']);
  });

  it('opens on the agent a link names', () => {
    render(tree({ agent: 'claude' }));
    expect(pressed()).toEqual(['Claude Code']);
  });

  it('goes to the agent of the search result that was opened', () => {
    hoisted.target = { id: 'claude-row' };
    render(tree());
    expect(screen.getByText('claude-row')).toBeInTheDocument();
  });
});
