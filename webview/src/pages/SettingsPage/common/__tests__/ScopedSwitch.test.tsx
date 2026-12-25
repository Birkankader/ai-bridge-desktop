import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import { SettingKey } from '@/types/settings';
import { chooseValue, offeredOptions } from '@/components/Select/__tests__/choose';

const state = vi.hoisted(() => ({
  scope: 'global' as 'global' | 'project',
  settings: {} as Record<string, unknown>,
  scopeSettings: {} as Record<string, unknown>,
  save: vi.fn(async () => {}),
  reset: vi.fn(async () => {}),
  saveClaude: vi.fn(async () => {}),
}));
vi.mock('@/contexts/ClaudeSettingsContext', () => ({
  useClaudeSettings: () => ({
    scope: state.scope, settings: state.settings, scopeSettings: state.scopeSettings, updateSetting: state.saveClaude,
  }),
}));
vi.mock('@/contexts/SettingsContext', () => ({
  useSettings: () => ({
    scope: state.scope, settings: state.settings, scopeSettings: state.scopeSettings,
    updateSettingWithScope: state.save, resetToGlobal: state.reset,
  }),
}));

import { ScopedClaudeSwitch, ScopedSwitch } from '../ScopedSwitch';

const draw = (key: SettingKey.LOW_RESOURCE_MODE | SettingKey.MESSAGE_NAVIGATOR = SettingKey.LOW_RESOURCE_MODE) =>
  render(<ScopedSwitch settingKey={key} label="Low resource mode" />);

beforeEach(() => {
  vi.clearAllMocks();
  state.scope = 'global';
  state.settings = {};
  state.scopeSettings = {};
});

describe('ScopedSwitch', () => {
  it('is a switch for all projects, at the app\'s own default until it is saved', () => {
    const first = draw();
    expect(screen.getByRole('switch', { name: 'Low resource mode' })).toHaveAttribute('aria-checked', 'false');
    first.unmount();
    draw(SettingKey.MESSAGE_NAVIGATOR);
    expect(screen.getByRole('switch')).toHaveAttribute('aria-checked', 'true');
    fireEvent.click(screen.getByRole('switch'));
    expect(state.save).toHaveBeenCalledWith(SettingKey.MESSAGE_NAVIGATOR, false, 'global', { throwOnError: true });
  });

  it('says for one project that it follows all projects, and what that means now', () => {
    state.scope = 'project';
    state.settings = { [SettingKey.LOW_RESOURCE_MODE]: true };
    draw();
    const choice = screen.getByRole('combobox', { name: 'Low resource mode' });
    expect(choice).toHaveValue('inherit');
    expect(offeredOptions(choice)).toEqual([
      { value: 'inherit', label: 'Same as all projects: On' }, { value: 'on', label: 'On' }, { value: 'off', label: 'Off' },
    ]);
  });

  it('saves a value of the project\'s own, and gives it back', () => {
    state.scope = 'project';
    const own = draw();
    chooseValue(screen.getByRole('combobox'), 'off');
    expect(state.save).toHaveBeenCalledWith(SettingKey.LOW_RESOURCE_MODE, false, 'project', { throwOnError: true });
    own.unmount();

    state.scopeSettings = { [SettingKey.LOW_RESOURCE_MODE]: false };
    draw();
    expect(screen.getByRole('combobox')).toHaveValue('off');
    chooseValue(screen.getByRole('combobox'), 'inherit');
    expect(state.reset).toHaveBeenCalledWith(SettingKey.LOW_RESOURCE_MODE, { throwOnError: true });
  });

  it('does the same for a switch of Claude Code\'s own file, which is on while nobody names it', () => {
    const drawClaude = () => render(<ScopedClaudeSwitch settingKey="fileCheckpointingEnabled" label="File checkpoints" />);
    const all = drawClaude();
    expect(screen.getByRole('switch')).toHaveAttribute('aria-checked', 'true');
    fireEvent.click(screen.getByRole('switch'));
    expect(state.saveClaude).toHaveBeenLastCalledWith('fileCheckpointingEnabled', false);
    all.unmount();

    // Off for all projects: the project shows that, not Claude Code's own default.
    state.scope = 'project';
    state.settings = { fileCheckpointingEnabled: false };
    const following = drawClaude();
    expect(screen.getByRole('combobox')).toHaveTextContent('Same as all projects: Off');
    chooseValue(screen.getByRole('combobox'), 'on');
    expect(state.saveClaude).toHaveBeenLastCalledWith('fileCheckpointingEnabled', true);
    following.unmount();

    state.scopeSettings = { fileCheckpointingEnabled: true };
    drawClaude();
    chooseValue(screen.getByRole('combobox'), 'inherit');
    expect(state.saveClaude).toHaveBeenLastCalledWith('fileCheckpointingEnabled', null);
  });
});
