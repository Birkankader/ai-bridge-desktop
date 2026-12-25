import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import { SettingKey, ThemeMode } from '@/types/settings';

const state = vi.hoisted(() => ({
  scope: 'project' as 'global' | 'project',
  settings: {} as Record<string, unknown>,
  scopeSettings: {} as Record<string, unknown>,
  save: vi.fn(),
  reset: vi.fn(),
}));
vi.mock('@/contexts/SettingsContext', () => ({
  useSettings: () => ({
    scope: state.scope, settings: state.settings, scopeSettings: state.scopeSettings,
    updateSetting: state.save, updateSettingWithScope: state.save, resetToGlobal: state.reset,
  }),
}));
vi.mock('@/utils/settingsScope', () => ({ useIsOverriddenByProject: () => () => false }));

import { DensityRow } from '../DensityRow';
import { LineSpacingRow } from '../LineSpacingRow';
import { ThemeRow } from '../ThemeRow';
import { UiLanguageRow } from '../UiLanguageRow';
import { UserMessageColorRow } from '../UserMessageColorRow';

beforeEach(() => {
  vi.clearAllMocks();
  state.scope = 'project';
  state.settings = {};
  state.scopeSettings = {};
});

describe('the look of one project', () => {
  it('shows the number in effect in grey while the project has none of its own', () => {
    state.settings = { [SettingKey.LINE_HEIGHT]: 1.9 };
    const following = render(<LineSpacingRow />);
    const field = screen.getByRole('spinbutton', { name: 'Line spacing' });
    expect(field).toHaveValue(null);
    expect(field).toHaveAttribute('placeholder', '1.9');
    expect(field).toHaveAttribute('title', 'Same as all projects');
    following.unmount();

    state.scopeSettings = { [SettingKey.LINE_HEIGHT]: 1.4 };
    render(<LineSpacingRow />);
    const own = screen.getByRole('spinbutton', { name: 'Line spacing' });
    expect(own).toHaveValue(1.4);
    expect(own).not.toHaveAttribute('title');
    fireEvent.change(own, { target: { value: '' } });
    expect(state.reset).toHaveBeenCalledWith(SettingKey.LINE_HEIGHT);
  });

  it('calls no colour of its own what it is: the colour of all projects, not the theme\'s', () => {
    const project = render(<UserMessageColorRow />);
    expect(screen.getByRole('button', { name: 'Same as all projects: Theme' })).toHaveAttribute('aria-pressed', 'true');
    project.unmount();
    state.settings = { [SettingKey.USER_MESSAGE_COLOR]: '#6a5cff' };
    const coloured = render(<UserMessageColorRow />);
    expect(screen.getByRole('button', { name: 'Same as all projects: #6A5CFF' })).toHaveAttribute('aria-pressed', 'true');
    coloured.unmount();
    state.scope = 'global';
    render(<UserMessageColorRow />);
    expect(screen.getByRole('button', { name: 'Theme' })).toHaveAttribute('aria-pressed', 'true');
  });

  it('names the value of all projects while the project follows it, and only then', () => {
    state.settings = { [SettingKey.THEME]: ThemeMode.DARK, [SettingKey.UI_DENSITY]: 'comfortable', uiLanguage: 'english' };
    const rows = <><ThemeRow /><DensityRow /><UiLanguageRow /></>;
    const following = render(rows);
    expect(screen.getByRole('radio', { name: 'Same as all projects: Dark' })).toBeChecked();
    expect(screen.getByRole('combobox', { name: 'Interface density' })).toHaveTextContent('Same as all projects: Comfortable');
    expect(screen.getByRole('combobox', { name: 'Interface language' })).toHaveTextContent('Same as all projects: English');
    following.unmount();

    // With a value of its own, the merged settings hold that one and not the one for all projects.
    state.scopeSettings = { [SettingKey.THEME]: ThemeMode.LIGHT };
    state.settings = { [SettingKey.THEME]: ThemeMode.LIGHT };
    render(rows);
    expect(screen.getByRole('radio', { name: 'Same as all projects' })).not.toBeChecked();
    // Nothing saved anywhere: the app's own defaults are what all projects follow.
    expect(screen.getByRole('combobox', { name: 'Interface density' })).toHaveTextContent('Same as all projects: Compact');
    expect(screen.getByRole('combobox', { name: 'Interface language' })).toHaveTextContent('Same as all projects: Türkçe');
  });
});
