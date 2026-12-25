import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { QueryClientProvider, type QueryClient } from '@tanstack/react-query';
import { createTestQueryClient } from '@/hooks/queries/__tests__/testQueryClient';
import { INSTALLED_AGENTS_KEY } from '@/hooks/useHarnessStatuses';
import { MessageType, type HarnessId, type HarnessStatus } from '@/shared';
import { AgentTabs } from '../AgentTabs';
import type { SettingEntry } from '../catalog';

const hoisted = vi.hoisted(() => ({
  settings: {} as Record<string, unknown>,
  own: {} as Record<string, unknown>,
  scope: 'global',
  target: null as { id: string } | null,
  answer: null as null | (() => Promise<unknown>),
  send: vi.fn(),
}));

vi.mock('@/contexts/SettingsContext', () => ({
  useSettings: () => ({ scope: hoisted.scope, settings: hoisted.settings, scopeSettings: hoisted.own }),
}));
vi.mock('../SettingsSearch', () => ({ useSettingsSearch: () => ({ target: hoisted.target }) }));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => ({ workingDirectory: '/project' }) }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ send: hoisted.send, subscribe: () => () => {} }) }));

const entry = (id: string, agent: SettingEntry['agent']): SettingEntry => ({
  id, agent, category: 'model', kind: 'row', keywords: '', component: () => null,
});
const ENTRIES = [entry('native-row', 'native'), entry('claude-row', 'claude'), entry('opencode-row', 'opencode')];

const found = (...installed: HarnessId[]): HarnessStatus[] => (['claude', 'opencode', 'deepseek', 'codex'] as const)
  .map((harness) => ({ harness, installed: installed.includes(harness), installable: harness !== 'claude' }));
const answerWith = (statuses: HarnessStatus[]) => { hoisted.answer = async () => ({ status: 'ok', harnesses: statuses }); };

let client: QueryClient;
const tree = (state?: unknown) => (
  <QueryClientProvider client={client}>
    <MemoryRouter initialEntries={[{ pathname: '/settings/model', state }]}>
      <AgentTabs entries={ENTRIES}>
        {(shown) => <ul>{shown.map((item) => <li key={item.id}>{item.id}</li>)}</ul>}
      </AgentTabs>
    </MemoryRouter>
  </QueryClientProvider>
);
const tabs = () => screen.getAllByRole('tab').map((tab) => tab.textContent);
const pressed = () => screen.getAllByRole('tab').filter((tab) => tab.getAttribute('aria-selected') === 'true').map((tab) => tab.textContent);
// The query tells its observers on a timer of its own, after the answer's promise settles.
const settle = () => act(async () => { for (let i = 0; i < 5; i++) await new Promise((resolve) => setTimeout(resolve, 0)); });

beforeEach(() => {
  client = createTestQueryClient();
  hoisted.settings = { harness: 'native' };
  hoisted.own = {};
  hoisted.scope = 'global';
  hoisted.target = null;
  window.localStorage.clear();
  answerWith(found('claude', 'opencode', 'deepseek', 'codex'));
  hoisted.send.mockReset();
  hoisted.send.mockImplementation((type: string) => (type === MessageType.GET_HARNESS_STATUS ? hoisted.answer!() : Promise.resolve({})));
});
afterEach(cleanup);

describe('AgentTabs', () => {
  it('opens on the agent new chats use and shows only its entries', async () => {
    render(tree());
    await settle();
    expect(pressed()).toEqual(['AI Bridge']);
    expect(screen.getByText('native-row')).toBeInTheDocument();
    expect(screen.queryByText('claude-row')).toBeNull();
  });

  it('says in sight what the switch chooses, and once to a screen reader', () => {
    render(tree());
    expect(screen.getByText('Agent settings to show')).toHaveAttribute('aria-hidden', 'true');
    expect(screen.getByRole('tablist', { name: 'Agent settings to show' })).toBeInTheDocument();
  });

  it('switches what is on screen without changing the default', async () => {
    render(tree());
    await settle();
    fireEvent.click(screen.getByRole('tab', { name: 'Claude Code' }));
    expect(pressed()).toEqual(['Claude Code']);
    expect(screen.getByText('claude-row')).toBeInTheDocument();
    expect(hoisted.settings.harness).toBe('native');
  });

  it('follows the default agent when it changes', async () => {
    const { rerender } = render(tree());
    await settle();
    fireEvent.click(screen.getByRole('tab', { name: 'OpenCode' }));
    hoisted.settings = { harness: 'claude' };
    rerender(tree());
    expect(pressed()).toEqual(['Claude Code']);
  });

  it('keeps the agent looked at while nobody picked another default', async () => {
    const { rerender } = render(tree());
    await settle();
    fireEvent.click(screen.getByRole('tab', { name: 'OpenCode' }));
    // The scope's own value arrives after the page was drawn.
    hoisted.own = { harness: 'native' };
    rerender(tree());
    expect(pressed()).toEqual(['OpenCode']);
    // The other scope brings its own along.
    hoisted.scope = 'project';
    hoisted.own = { harness: 'claude' };
    hoisted.settings = { harness: 'claude' };
    rerender(tree());
    expect(pressed()).toEqual(['OpenCode']);
    // Picked in the row above, on this scope.
    hoisted.own = { harness: 'native' };
    hoisted.settings = { harness: 'native' };
    rerender(tree());
    expect(pressed()).toEqual(['AI Bridge']);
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

describe('AgentTabs and the agents this computer has', () => {
  it('lists the built-in agent and the ones found, and keeps the rest under Set up another agent', async () => {
    answerWith(found('opencode'));
    render(tree());
    await settle();
    expect(tabs()).toEqual(['AI Bridge', 'OpenCode']);

    const others = screen.getByRole('button', { name: 'Set up another agent' });
    expect(others).toHaveAttribute('aria-expanded', 'false');
    fireEvent.click(others);
    expect(others).toHaveAttribute('aria-expanded', 'true');
    const box = document.getElementById(others.getAttribute('aria-controls')!)!;
    expect(box).toHaveTextContent('Optional agents not found on this computer.');
    expect([...box.querySelectorAll('[data-other-agent]')].map((row) => row.getAttribute('data-other-agent'))).toEqual(['claude', 'deepseek', 'codex']);
    expect(within(box.querySelector('[data-other-agent="claude"]') as HTMLElement).getByText('Not found')).toBeInTheDocument();

    // Showing one's setup brings its tab, and the focus onto it.
    fireEvent.click(within(box).getByRole('button', { name: 'Show setup: Claude Code' }));
    expect(tabs()).toEqual(['AI Bridge', 'Claude Code', 'OpenCode']);
    expect(pressed()).toEqual(['Claude Code']);
    expect(document.activeElement).toBe(screen.getByRole('tab', { name: 'Claude Code' }));
    expect(screen.getByText('claude-row')).toBeInTheDocument();
    expect([...box.querySelectorAll('[data-other-agent]')].map((row) => row.getAttribute('data-other-agent'))).toEqual(['deepseek', 'codex']);
  });

  it('keeps the tab of a default agent that is not found', async () => {
    hoisted.settings = { harness: 'claude' };
    answerWith(found());
    render(tree());
    await settle();
    expect(tabs()).toEqual(['AI Bridge', 'Claude Code']);
    expect(pressed()).toEqual(['Claude Code']);
  });

  it('starts from the built-in and the default agent with nothing known, and only adds when the answer comes', async () => {
    hoisted.settings = { harness: 'opencode' };
    let reply!: (value: unknown) => void;
    hoisted.answer = () => new Promise((resolve) => { reply = resolve; });
    render(tree());
    expect(tabs()).toEqual(['AI Bridge', 'OpenCode']);
    fireEvent.click(screen.getByRole('button', { name: 'Set up another agent' }));
    expect(screen.getAllByText('Checking…')).toHaveLength(3);

    await act(async () => reply({ status: 'ok', harnesses: found('deepseek') }));
    await settle();
    // OpenCode was not found, and stays: a list never shrinks under the pointer.
    expect(tabs()).toEqual(['AI Bridge', 'OpenCode', 'DeepSeek Harness']);
  });

  it('lists what the last answer found before this one comes, and remembers this one', async () => {
    window.localStorage.setItem(INSTALLED_AGENTS_KEY, JSON.stringify(['deepseek']));
    hoisted.answer = () => new Promise(() => {});
    render(tree());
    expect(tabs()).toEqual(['AI Bridge', 'DeepSeek Harness']);
    cleanup();

    client = createTestQueryClient();
    answerWith(found('claude'));
    render(tree());
    await settle();
    expect(JSON.parse(window.localStorage.getItem(INSTALLED_AGENTS_KEY)!)).toEqual(['claude']);
  });

  it('shows the agent of a search result on an agent that was not found', async () => {
    answerWith(found());
    hoisted.target = { id: 'opencode-row' };
    render(tree());
    await settle();
    expect(tabs()).toContain('OpenCode');
    expect(pressed()).toEqual(['OpenCode']);
    expect(screen.getByText('opencode-row')).toBeInTheDocument();
  });

  it('marks nothing missing when the check fails, and offers to check again', async () => {
    hoisted.answer = async () => { throw new Error('down'); };
    render(tree());
    await settle();
    expect(tabs()).toEqual(['AI Bridge']);
    fireEvent.click(screen.getByRole('button', { name: 'Set up another agent' }));
    expect(screen.getByRole('alert')).toHaveTextContent('Could not check the agents. Try again.');
    expect(screen.queryByText('Not found')).toBeNull();

    answerWith(found('claude'));
    fireEvent.click(screen.getByRole('button', { name: 'Check again' }));
    await settle();
    expect(tabs()).toEqual(['AI Bridge', 'Claude Code']);
  });

  it('has nothing left to set up when every agent is offered', async () => {
    render(tree());
    await settle();
    expect(tabs()).toEqual(['AI Bridge', 'Claude Code', 'OpenCode', 'DeepSeek Harness', 'Codex']);
    expect(screen.queryByRole('button', { name: 'Set up another agent' })).toBeNull();
  });
});
