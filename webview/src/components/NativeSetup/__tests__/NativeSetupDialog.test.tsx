import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { SettingKey } from '@/types/settings';
import { NATIVE_SETUP_CLOSED_EVENT, openNativeSetup } from '@/utils/openNativeSetup';

const provider = vi.hoisted(() => ({ data: undefined as unknown }));
const appSettings = vi.hoisted(() => ({ updateSettingWithScope: vi.fn() }));

vi.mock('@/pages/SettingsPage/Model/useNativeProvider', () => ({
  useNativeProvider: () => ({ data: provider.data, update: vi.fn(), models: vi.fn(), test: vi.fn() }),
}));
vi.mock('@/contexts/SettingsContext', () => ({
  useSettingsOrNull: () => ({ isLoading: false, settings: {}, updateSettingWithScope: appSettings.updateSettingWithScope }),
}));

import { NativeSetupHost } from '../NativeSetupDialog';

const dialog = () => screen.queryByRole('dialog', { name: 'Connect the built-in agent' });

beforeEach(() => {
  provider.data = { id: 'default', endpoint: '', model: 'GLM-5.3-Flash', hasApiKey: false, profiles: [] };
  appSettings.updateSettingWithScope.mockReset().mockResolvedValue(undefined);
});
afterEach(cleanup);

describe('the setup dialog', () => {
  it('opens on the window event, with the setup inside', () => {
    render(<NativeSetupHost />);
    expect(dialog()).toBeNull();
    act(() => openNativeSetup());
    expect(dialog()).toBeInTheDocument();
    expect(screen.getByLabelText('Endpoint URL')).toBeInTheDocument();
  });

  it('marks the setup closed for good when skipped, and tells the window it closed', () => {
    const closed = vi.fn();
    window.addEventListener(NATIVE_SETUP_CLOSED_EVENT, closed);
    try {
      render(<NativeSetupHost />);
      act(() => openNativeSetup());
      fireEvent.click(screen.getByRole('button', { name: 'Skip for now' }));
    } finally {
      window.removeEventListener(NATIVE_SETUP_CLOSED_EVENT, closed);
    }
    expect(dialog()).toBeNull();
    expect(appSettings.updateSettingWithScope).toHaveBeenCalledWith(SettingKey.NATIVE_SETUP_CLOSED, true, 'global');
    expect(closed).toHaveBeenCalledTimes(1);
  });

  it('closes on Escape the same way, and opens again on the next request', () => {
    render(<NativeSetupHost />);
    act(() => openNativeSetup());
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(dialog()).toBeNull();
    expect(appSettings.updateSettingWithScope).toHaveBeenCalledWith(SettingKey.NATIVE_SETUP_CLOSED, true, 'global');
    act(() => openNativeSetup());
    expect(dialog()).toBeInTheDocument();
  });
});
