import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';
import { QueryClientProvider } from '@tanstack/react-query';
import { createTestQueryClient } from '@/hooks/queries/__tests__/testQueryClient';
import type { HarnessStatus } from '@/shared';
import { ClaudeStatusPanel } from '../ClaudeStatusPanel';

const hoisted = vi.hoisted(() => ({
  answer: (async () => ({})) as () => Promise<unknown>,
  target: null as { id: string } | null,
}));
// The same functions at every render, as the real hook gives them.
vi.mock('@/hooks/useBridge', () => {
  const bridge = { send: () => hoisted.answer(), subscribe: () => () => {} };
  return { useBridge: () => bridge };
});
vi.mock('@/contexts/SettingsContext', () => ({
  useSettings: () => ({ settings: { harness: 'native' }, scopeSettings: {}, updateSetting: async () => {} }),
}));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => ({ workingDirectory: '/project' }) }));
vi.mock('../../SettingsSearch', () => ({ useSettingsSearch: () => ({ target: hoisted.target }) }));

const answerWith = (claude: Partial<HarnessStatus>) => {
  hoisted.answer = async () => ({ status: 'ok', harnesses: [{ harness: 'claude', installed: true, installable: false, ...claude }] });
};
// The query tells its observers on a timer of its own, after the answer's promise settles.
const settle = () => act(async () => { for (let i = 0; i < 10; i++) await new Promise((resolve) => setTimeout(resolve, 0)); });
const draw = async () => {
  render(<QueryClientProvider client={createTestQueryClient()}><ClaudeStatusPanel /></QueryClientProvider>);
  await settle();
};

beforeEach(() => {
  hoisted.target = null;
  answerWith({ version: '2.1.0' });
});

describe('ClaudeStatusPanel', () => {
  it('leaves a Claude Code that is found and well to its version and path rows', async () => {
    await draw();
    expect(screen.queryByText('Installation')).toBeNull();
  });

  it('draws nothing while the first check runs', async () => {
    hoisted.answer = () => new Promise(() => {});
    await draw();
    expect(screen.queryByText('Installation')).toBeNull();
  });

  it('says that Claude Code was not found', async () => {
    answerWith({ installed: false });
    await draw();
    expect(screen.getByText('Installation')).toBeInTheDocument();
    expect(screen.getByText('Not found')).toBeInTheDocument();
  });

  it('says what is wrong with one that was found', async () => {
    answerWith({ error: 'claude --version did not answer' });
    await draw();
    expect(screen.getByText(/did not answer/)).toBeInTheDocument();
  });

  it('says that the check itself failed, and does not ask again and again', async () => {
    const ask = vi.fn(async () => { throw new Error('down'); });
    hoisted.answer = ask;
    await draw();
    expect(await screen.findByRole('alert')).toHaveTextContent('Could not check the agents. Try again.');
    await settle();
    // The panel's own check, and the card's when it was drawn.
    expect(ask).toHaveBeenCalledTimes(2);
  });

  it('stays while it checks again, and goes once Claude Code is there', async () => {
    answerWith({ installed: false });
    await draw();
    let reply!: (value: unknown) => void;
    hoisted.answer = () => new Promise((resolve) => { reply = resolve; });
    fireEvent.click(screen.getByRole('button', { name: 'Check again' }));
    await settle();
    expect(screen.getByText('Installation')).toBeInTheDocument();
    reply({ status: 'ok', harnesses: [{ harness: 'claude', installed: true, installable: false }] });
    await settle();
    expect(screen.queryByText('Installation')).toBeNull();
  });

  it('is there for someone a search sent to it', async () => {
    hoisted.target = { id: 'claude-status' };
    await draw();
    expect(screen.getByText('Installation')).toBeInTheDocument();
    expect(screen.getByText('Ready')).toBeInTheDocument();
  });
});
