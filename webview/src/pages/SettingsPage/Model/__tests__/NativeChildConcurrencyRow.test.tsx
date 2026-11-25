import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { i18n } from '@/i18n';
import { NativeChildConcurrencyRow } from '../NativeChildConcurrencyRow';
import { chooseValue, offeredOptions } from '@/components/Select/__tests__/choose';

const state = vi.hoisted(() => ({
  scope: 'global' as 'global' | 'project',
  scopeSettings: {} as Record<string, unknown>,
  updateSetting: vi.fn(),
}));
vi.mock('@/contexts/SettingsContext', () => ({
  useSettings: () => ({ scope: state.scope, scopeSettings: state.scopeSettings, updateSetting: state.updateSetting }),
}));
afterEach(() => {
  cleanup();
  state.updateSetting.mockClear();
});

describe('child agents at once', () => {
  it('offers one to eight, three by default, and saves the choice as a number', () => {
    state.scope = 'global';
    state.scopeSettings = {};
    render(<NativeChildConcurrencyRow />);
    const select = screen.getByRole('combobox', { name: 'Child agents at once' });
    expect(select).toHaveValue('3');
    expect(offeredOptions(select).map(option => option.label)).toEqual(['1', '2', '3', '4', '5', '6', '7', '8']);
    expect(screen.getByText(i18n.t('native.childConcurrencyDescription', { ns: 'settings', value: 3 }))).toBeVisible();
    chooseValue(select, '6');
    expect(state.updateSetting).toHaveBeenCalledWith('nativeChildConcurrency', 6);
  });

  it('shows a stored value and treats one out of range as the default', () => {
    state.scope = 'global';
    state.scopeSettings = { nativeChildConcurrency: 5 };
    const view = render(<NativeChildConcurrencyRow />);
    expect(screen.getByRole('combobox')).toHaveValue('5');
    state.scopeSettings = { nativeChildConcurrency: 12 };
    view.rerender(<NativeChildConcurrencyRow />);
    expect(screen.getByRole('combobox')).toHaveValue('3');
  });

  it('is read from the global file only, so the project tab cannot change it', () => {
    state.scope = 'project';
    state.scopeSettings = {};
    render(<NativeChildConcurrencyRow />);
    expect(screen.getByRole('combobox')).toBeDisabled();
    expect(screen.getByText(i18n.t('native.computerUseGlobalOnly', { ns: 'settings' }))).toBeVisible();
  });
});
