import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/react';
import { toModelAlias } from '@/types/models';
import type { ModelInfo } from '@/types/slashCommand';

/**
 * The Default Model row of Settings > Model showed an EMPTY dropdown for anyone
 * who had picked a model: the saved value was handed to the picker folded down
 * to a coarse family alias ("opus[1m]" -> "opus"), no option carries that folded
 * value, and an unmatched Select renders nothing at all.
 *
 * These lock the round-trip: whatever the settings file holds must select the
 * row the user chose, and picking a row must save a value that selects it again.
 */

const updateClaudeSettingMock = vi.fn();
const updateSettingMock = vi.fn();
let mockAppSettings: Record<string, unknown> = {};
let mockClaudeSettings: Record<string, unknown> = {};
let mockModels: ModelInfo[] = [];

vi.mock('@/contexts/SettingsContext', () => ({
  // Rows read project-override info through this; null = nothing overridden.
  useSettingsOrNull: () => null,
  useSettings: () => ({ settings: mockAppSettings, scopeSettings: mockAppSettings, updateSetting: updateSettingMock, ideAttached: false, ideProduct: '' }),
}));
vi.mock('@/contexts/ClaudeSettingsContext', () => ({
  // Rows read project-override info through this; null = nothing overridden.
  useClaudeSettingsOrNull: () => null,
  useClaudeSettings: () => ({ settings: mockClaudeSettings, updateSetting: updateClaudeSettingMock }),
}));
vi.mock('@/contexts/CliConfigContext', () => ({
  useCliConfig: () => ({ controlResponse: { response: { response: { models: mockModels } } } }),
}));
vi.mock('@/hooks/useVersionInfo', () => ({ useVersionInfo: () => ({ cliVersion: '2.1.170' }) }));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDir: () => ({ workingDirectory: '/tmp' }) }));
// Every agent is offered here; which ones are installed is HarnessRow.test's subject.
vi.mock('@/hooks/useHarnessStatuses', () => ({
  useOfferedAgents: () => ({ offered: ['native', 'claude', 'opencode', 'deepseek'], statuses: null, installed: null, checking: false, error: false, refresh: vi.fn() }),
}));
vi.mock('@/contexts/FableProbeContext', () => ({
  useFableProbe: () => ({ probedAvailable: null, probeFableAvailability: vi.fn() }),
  shouldProbeFable: () => false,
}));

import { HarnessRow } from '../HarnessRow';
import { DefaultModelRow } from '../DefaultModelRow';
import { SyncModelRow } from '../SyncModelRow';

/** The rows the Model page shows above the harness list. */
const ModelSettings = () => <><HarnessRow /><DefaultModelRow /><SyncModelRow /></>;

/** The catalog a real account serves, Fable row included. */
const CATALOG: ModelInfo[] = [
  {
    value: 'default',
    resolvedModel: 'claude-opus-5[1m]',
    displayName: 'Default (recommended)',
    description: 'Opus 5 with 1M context · Best for everyday tasks',
  },
  { value: 'fable', resolvedModel: 'claude-fable-5', displayName: 'Fable', description: 'Fable 5 · creative' },
  {
    value: 'opus[1m]',
    resolvedModel: 'claude-opus-5[1m]',
    displayName: 'Opus (1M context)',
    description: 'Opus 5 with 1M context · hard tasks',
  },
  { value: 'sonnet', resolvedModel: 'claude-sonnet-5', displayName: 'Sonnet', description: 'Sonnet 5 · everyday' },
  { value: 'haiku', resolvedModel: 'claude-haiku-4-5-20251001', displayName: 'Haiku', description: 'Haiku 4.5 · fast' },
];

/** The label the Default Model dropdown currently displays. */
function modelTriggerLabel(): string {
  return screen.getByRole('combobox', { name: 'Default model' }).textContent ?? '';
}

beforeEach(() => {
  updateClaudeSettingMock.mockReset();
  updateSettingMock.mockReset();
  mockAppSettings = { syncModelToDefault: true };
  mockClaudeSettings = {};
  mockModels = CATALOG;
});

describe('Settings > Model — Default Model dropdown', () => {
  it('displays the saved model, not an empty trigger', () => {
    // The regression: this exact value rendered a blank dropdown.
    mockClaudeSettings = { model: 'opus[1m]' };
    render(<ModelSettings />);
    expect(modelTriggerLabel()).toContain('Opus (1M context)');
  });

  it('displays every catalog row a user could have saved', () => {
    for (const row of CATALOG.filter((m) => m.value !== 'default')) {
      mockClaudeSettings = { model: row.value };
      const { unmount } = render(<ModelSettings />);
      expect(modelTriggerLabel()).toContain(row.displayName);
      unmount();
    }
  });

  it('shows the default row when no model is saved', () => {
    mockClaudeSettings = {};
    render(<ModelSettings />);
    expect(modelTriggerLabel()).toContain('Default (recommended)');
  });

  it('shows a default label before the CLI has served a catalog', () => {
    mockModels = [];
    mockClaudeSettings = {};
    render(<ModelSettings />);
    expect(modelTriggerLabel().trim()).not.toBe('');
  });

  it('rules out the folded-alias value that caused the blank dropdown', () => {
    // The old code passed `toModelAlias(saved)` as the Select value. Assert here
    // that no option carries that folded value, so the shape of the bug is
    // pinned even though the buggy line is gone: were it reintroduced, the
    // Select would again match nothing and render blank.
    const optionValues = ['', ...CATALOG.filter((m) => m.value !== 'default').map((m) => m.value)];
    expect(toModelAlias('opus[1m]')).toBe('opus');
    expect(optionValues).not.toContain(toModelAlias('opus[1m]'));
  });
});

describe('Settings > Model — agent harness', () => {
  it('runs the built-in agent by default and keeps the Default Model row', () => {
    render(<ModelSettings />);
    expect(screen.getByRole('combobox', { name: 'Default agent for new chats' }).textContent).toContain('AI Bridge');
    expect(screen.getByRole('combobox', { name: 'Default model' })).toBeTruthy();
  });

  it('saves the chosen harness', () => {
    render(<ModelSettings />);
    fireEvent.click(screen.getByRole('combobox', { name: 'Default agent for new chats' }));
    fireEvent.click(screen.getByRole('option', { name: 'OpenCode' }));
    expect(updateSettingMock).toHaveBeenCalledWith('harness', 'opencode');
  });

  it("keeps Claude's model rows visible but disabled, with the reason, while a harness serves the catalog", () => {
    // Writing a harness model id into Claude's native `model` would break the
    // next Claude chat, so the rows that write it cannot be changed here. They
    // stay on screen so the setting can still be found and its value read.
    mockAppSettings = { syncModelToDefault: true, harness: 'opencode' };
    mockClaudeSettings = { model: 'opus[1m]' };
    mockModels = [{ value: 'opencode/big-pickle', displayName: 'Big Pickle', description: '' } as ModelInfo];
    render(<ModelSettings />);
    expect(screen.getByRole('combobox', { name: 'Default model' })).toBeDisabled();
    expect(modelTriggerLabel()).toContain('opus[1m]');
    expect(screen.getByRole('switch', { name: 'Sync model changes to default' })).toBeDisabled();
    // The reason is said once, by the Claude Code box the rows sit in (catalog.test.ts),
    // not repeated under each row.
    expect(screen.queryByText(/Applies to Claude Code chats/)).toBeNull();
    expect(screen.getByText(/OpenCode starts on its own default model/)).toBeTruthy();
  });
});
