import { describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { DEFAULT_SETTINGS, ThemeMode, type SettingsState } from '@/types/settings';
import { ThemeRow } from '../ThemeRow';

const panel = {
  settings: DEFAULT_SETTINGS,
  scopeSettings: {} as Partial<SettingsState>,
  scope: 'project',
  updateSetting: vi.fn(),
  resetToGlobal: vi.fn(),
};
vi.mock('@/contexts/SettingsContext', () => ({ useSettings: () => panel, useSettingsOrNull: () => panel }));
vi.mock('@/utils/settingsScope', () => ({ useIsOverriddenByProject: () => () => false }));

describe('theme cards', () => {
  it('selects a preset, edits a custom color, and restores the global palette', async () => {
    const palette = { background: '#223344', accent: '#ff7744' };
    panel.scopeSettings = { theme: ThemeMode.CUSTOM, customTheme: palette };
    render(<ThemeRow />);
    expect(screen.getByRole('radio', { name: 'Custom' })).toBeChecked();
    fireEvent.change(screen.getByLabelText('Accent color'), { target: { value: '#0088aa' } });
    expect(panel.updateSetting).toHaveBeenCalledWith('customTheme', { ...palette, accent: '#0088aa' });
    fireEvent.click(screen.getByRole('radio', { name: 'Modern Technical' }));
    expect(panel.updateSetting).toHaveBeenCalledWith('theme', 'modern-technical');
    fireEvent.click(screen.getByRole('radio', { name: 'Same as all projects' }));
    await waitFor(() => expect(panel.resetToGlobal.mock.calls.map(call => call[0])).toEqual(['customTheme', 'theme']));
  });
});
