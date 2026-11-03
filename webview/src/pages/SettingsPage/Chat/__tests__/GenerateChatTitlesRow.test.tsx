import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { SettingKey } from '@/types/settings';
import { GenerateChatTitlesRow } from '../GenerateChatTitlesRow';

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

describe('generated chat titles', () => {
  it('is on by default and turns off on the global tab', () => {
    state.scope = 'global';
    state.scopeSettings = {};
    render(<GenerateChatTitlesRow />);
    const toggle = screen.getByRole('switch');
    expect(toggle).toBeChecked();
    fireEvent.click(toggle);
    expect(state.updateSetting).toHaveBeenCalledWith(SettingKey.GENERATE_CHAT_TITLES, false);
  });

  it('cannot be set per project', () => {
    state.scope = 'project';
    state.scopeSettings = {};
    render(<GenerateChatTitlesRow />);
    expect(screen.getByRole('switch')).toBeDisabled();
  });
});
