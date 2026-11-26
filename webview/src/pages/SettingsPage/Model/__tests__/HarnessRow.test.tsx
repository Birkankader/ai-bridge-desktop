import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, render, screen } from '@testing-library/react';
import { QueryClientProvider, type QueryClient } from '@tanstack/react-query';
import { createTestQueryClient } from '@/hooks/queries/__tests__/testQueryClient';
import { chooseValue, offeredOptions } from '@/components/Select/__tests__/choose';
import type { HarnessStatus } from '@/shared';

const hoisted = vi.hoisted(() => ({
  settings: {} as Record<string, unknown>,
  updateSetting: vi.fn(),
  send: vi.fn(),
}));

vi.mock('@/contexts/SettingsContext', () => ({
  useSettingsOrNull: () => null,
  useSettings: () => ({ settings: hoisted.settings, scopeSettings: hoisted.settings, updateSetting: hoisted.updateSetting }),
}));
vi.mock('@/contexts/ClaudeSettingsContext', () => ({ useClaudeSettingsOrNull: () => null }));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => ({ workingDirectory: '/project' }) }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ send: hoisted.send, subscribe: () => () => {} }) }));

import { HarnessRow } from '../HarnessRow';

const found = (...installed: string[]): HarnessStatus[] => (['claude', 'opencode', 'deepseek'] as const)
  .map((harness) => ({ harness, installed: installed.includes(harness), installable: harness !== 'claude' }));

let client: QueryClient;
const renderRow = () => render(<QueryClientProvider client={client}><HarnessRow /></QueryClientProvider>);
const trigger = () => screen.getByRole('combobox', { name: 'Default agent for new chats' });
// The query tells its observers on a timer of its own, after the answer's promise settles.
const settle = () => act(async () => { for (let i = 0; i < 5; i++) await new Promise((resolve) => setTimeout(resolve, 0)); });

beforeEach(() => {
  client = createTestQueryClient();
  window.localStorage.clear();
  hoisted.settings = { harness: 'native' };
  hoisted.updateSetting.mockReset();
  hoisted.send.mockReset();
  hoisted.send.mockResolvedValue({ status: 'ok', harnesses: found('opencode') });
});
afterEach(cleanup);

describe('HarnessRow', () => {
  it('offers the built-in agent and the agents found on this computer', async () => {
    renderRow();
    await settle();
    expect(offeredOptions(trigger())).toEqual([
      { value: 'native', label: 'AI Bridge' },
      { value: 'opencode', label: 'OpenCode' },
    ]);
    chooseValue(trigger(), 'opencode');
    expect(hoisted.updateSetting).toHaveBeenCalledWith('harness', 'opencode');
  });

  it('keeps a default agent that is not found chosen, says so, and never rewrites the setting', async () => {
    hoisted.settings = { harness: 'claude' };
    renderRow();
    await settle();
    expect(trigger()).toHaveTextContent('Claude Code (not installed)');
    expect(offeredOptions(trigger())).toEqual([
      { value: 'native', label: 'AI Bridge' },
      { value: 'claude', label: 'Claude Code (not installed)' },
      { value: 'opencode', label: 'OpenCode' },
    ]);
    expect(hoisted.updateSetting).not.toHaveBeenCalled();
  });

  it('offers the default agent before the check answers, without a word on it', () => {
    hoisted.settings = { harness: 'deepseek' };
    hoisted.send.mockReturnValue(new Promise(() => {}));
    renderRow();
    expect(offeredOptions(trigger())).toEqual([
      { value: 'native', label: 'AI Bridge' },
      { value: 'deepseek', label: 'DeepSeek Harness' },
    ]);
  });
});
