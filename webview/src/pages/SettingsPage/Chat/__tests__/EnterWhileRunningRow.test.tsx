import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { SettingKey } from '@/types/settings';
import { EnterWhileRunningRow } from '../EnterWhileRunningRow';
import { chooseValue, offeredOptions } from '@/components/Select/__tests__/choose';

const state = vi.hoisted(() => ({
  scopeSettings: {} as Record<string, unknown>,
  save: vi.fn(),
}));
vi.mock('@/contexts/SettingsContext', () => {
  const value = () => ({ scope: 'global', scopeSettings: state.scopeSettings, overrides: [], updateSettingWithScope: state.save });
  return { useSettings: value, useSettingsOrNull: value };
});
afterEach(() => {
  cleanup();
  state.save.mockClear();
});

describe('what the send key does while a reply is running', () => {
  it('queues by default and offers the three choices', () => {
    state.scopeSettings = {};
    render(<EnterWhileRunningRow />);
    const select = screen.getByRole('combobox', { name: 'While a reply is running, the send key' });
    expect(select).toHaveValue('queue');
    expect(offeredOptions(select).map(option => option.value)).toEqual(['queue', 'steer', 'interrupt']);
    expect(screen.getByText('Alt+Enter always stops the reply and sends.')).toBeInTheDocument();
  });

  it('saves the choice under its key', () => {
    state.scopeSettings = {};
    render(<EnterWhileRunningRow />);
    chooseValue(screen.getByRole('combobox'), 'interrupt');
    expect(state.save).toHaveBeenCalledWith(SettingKey.ENTER_WHILE_RUNNING, 'interrupt', 'global', { throwOnError: true });
  });

  it('shows a saved choice, and treats an unknown value as the default', () => {
    state.scopeSettings = { [SettingKey.ENTER_WHILE_RUNNING]: 'steer' };
    const view = render(<EnterWhileRunningRow />);
    expect(screen.getByRole('combobox')).toHaveValue('steer');
    state.scopeSettings = { [SettingKey.ENTER_WHILE_RUNNING]: 'stop' };
    view.rerender(<EnterWhileRunningRow />);
    expect(screen.getByRole('combobox')).toHaveValue('queue');
  });
});
