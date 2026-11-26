import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { QueryClientProvider, type QueryClient } from '@tanstack/react-query';
import { createTestQueryClient } from '@/hooks/queries/__tests__/testQueryClient';
import { ChatHarnessContext } from '@/hooks/useChatHarness';
import { INSTALLED_AGENTS_KEY } from '@/hooks/useHarnessStatuses';
import { Route } from '@/router/routes';
import { MessageType, type HarnessId, type HarnessStatus } from '@/shared';

const hoisted = vi.hoisted(() => ({
  reset: vi.fn(),
  openSettingsAt: vi.fn(),
  send: vi.fn(),
}));

vi.mock('@/contexts/SessionContext', () => ({ useSessionContext: () => ({ resetToNewSession: hoisted.reset }) }));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => ({ workingDirectory: '/project' }) }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ send: hoisted.send, subscribe: () => () => {} }) }));
vi.mock('@/utils/openSettingsAt', () => ({ openSettingsAt: (...args: unknown[]) => hoisted.openSettingsAt(...args) }));

import { ChatAgentMissingNotice } from '../ChatAgentMissingNotice';

const STATUSES: HarnessStatus[] = [
  { harness: 'claude', installed: false, installable: false },
  { harness: 'opencode', installed: true, installable: true },
  { harness: 'deepseek', installed: false, installable: true },
];
const MESSAGE = 'This chat runs on Claude Code, which was not found on this computer.';

let client: QueryClient;
const renderOn = (agent: HarnessId) => render(
  <QueryClientProvider client={client}>
    <ChatHarnessContext.Provider value={agent}><ChatAgentMissingNotice /></ChatHarnessContext.Provider>
  </QueryClientProvider>,
);
// The query tells its observers on a timer of its own, after the answer's promise settles.
const settle = () => act(async () => { for (let i = 0; i < 5; i++) await new Promise((resolve) => setTimeout(resolve, 0)); });

beforeEach(() => {
  client = createTestQueryClient();
  window.localStorage.clear();
  hoisted.reset.mockClear();
  hoisted.openSettingsAt.mockClear();
  hoisted.send.mockReset();
  hoisted.send.mockResolvedValue({ status: 'ok', harnesses: STATUSES });
});
afterEach(cleanup);

describe('ChatAgentMissingNotice', () => {
  it('says so when this window\'s check did not find the chat\'s agent, and leads to its setup or a new chat', async () => {
    renderOn('claude');
    await settle();
    expect(screen.getByText(MESSAGE)).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Set up the agent' }));
    expect(hoisted.openSettingsAt).toHaveBeenCalledWith(Route.SETTINGS_MODEL, { agent: 'claude' });
    fireEvent.click(screen.getByRole('button', { name: 'New chat' }));
    expect(hoisted.reset).toHaveBeenCalledTimes(1);
  });

  it('says nothing while the check runs, and nothing from what an earlier check remembered', async () => {
    // The remembered list does not have Claude Code: that is not this window's answer.
    window.localStorage.setItem(INSTALLED_AGENTS_KEY, JSON.stringify(['opencode']));
    let reply!: (value: unknown) => void;
    hoisted.send.mockReturnValue(new Promise((resolve) => { reply = resolve; }));
    renderOn('claude');
    await settle();
    expect(screen.queryByText(MESSAGE)).toBeNull();

    await act(async () => reply({ status: 'ok', harnesses: STATUSES }));
    await settle();
    expect(screen.getByText(MESSAGE)).toBeInTheDocument();
  });

  it('says nothing for an agent that is there, or when the check fails', async () => {
    renderOn('opencode');
    await settle();
    expect(screen.queryByRole('button', { name: 'Set up the agent' })).toBeNull();
    cleanup();

    client = createTestQueryClient();
    hoisted.send.mockRejectedValue(new Error('down'));
    renderOn('claude');
    await settle();
    expect(screen.queryByText(MESSAGE)).toBeNull();
  });

  it('asks nothing for a chat on the built-in agent', async () => {
    renderOn('native');
    await settle();
    expect(hoisted.send.mock.calls.filter(([type]) => type === MessageType.GET_HARNESS_STATUS)).toHaveLength(0);
    expect(screen.queryByRole('button', { name: 'Set up the agent' })).toBeNull();
  });
});
