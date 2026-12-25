import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { SettingKey } from '@/types/settings';

const settings = {
  scope: 'global' as 'global' | 'project',
  settings: {} as Record<string, unknown>,
  scopeSettings: {} as Record<string, unknown>,
  updateSettingWithScope: vi.fn().mockResolvedValue(undefined),
  resetToGlobal: vi.fn().mockResolvedValue(undefined),
};

vi.mock('@/contexts/SettingsContext', () => ({ useSettings: () => settings, useSettingsOrNull: () => settings }));
vi.mock('@/utils/settingsScope', () => ({ useIsOverriddenByProject: () => () => false }));
vi.mock('@/components/Select', () => ({
  Select: ({ value, options, onChange, ariaLabel }: { value: string; options: { value: string; label: string }[]; onChange: (next: string) => void; ariaLabel: string }) => (
    <select aria-label={ariaLabel} value={value} onChange={event => onChange(event.target.value)}>
      {options.map(option => <option key={option.value} value={option.value}>{option.label}</option>)}
    </select>
  ),
}));

import { FontSizeRow } from '../FontSizeRow';

const select = () => screen.getByRole('combobox', { name: 'Font size' }) as HTMLSelectElement;
const names = () => [...select().options].map(option => option.text);

beforeEach(() => {
  settings.scope = 'global';
  settings.settings = {};
  settings.scopeSettings = {};
  settings.updateSettingWithScope.mockClear();
  settings.resetToGlobal.mockClear();
});

describe('FontSizeRow', () => {
  it('offers Small, Medium and Large, and starts at Small', () => {
    render(<FontSizeRow />);
    expect(names()).toEqual(['Small', 'Medium', 'Large']);
    expect(select().value).toBe('12');
  });

  it('saves a choice at once as the same fontSize setting', async () => {
    render(<FontSizeRow />);
    fireEvent.change(select(), { target: { value: '15' } });
    await waitFor(() => expect(settings.updateSettingWithScope).toHaveBeenCalledWith(
      SettingKey.FONT_SIZE, 15, 'global', { throwOnError: true },
    ));
  });

  it('shows a size written by hand as it is, instead of rounding it to a choice', () => {
    settings.scopeSettings = { [SettingKey.FONT_SIZE]: 20 };
    render(<FontSizeRow />);
    expect(names()).toEqual(['Small', 'Medium', 'Large', 'Custom (20)']);
    expect(select().value).toBe('20');
  });

  it('names the size a project follows, one written by hand included', () => {
    settings.scope = 'project';
    settings.settings = { [SettingKey.FONT_SIZE]: 15 };
    const view = render(<FontSizeRow />);
    expect(select().value).toBe('inherit');
    expect(names()[0]).toBe('Same as all projects: Large');
    settings.settings = { [SettingKey.FONT_SIZE]: 20 };
    view.rerender(<FontSizeRow />);
    view.unmount();
    render(<FontSizeRow />);
    expect(names()).toEqual(['Same as all projects: Custom (20)', 'Small', 'Medium', 'Large']);
  });

  it('lets a project follow the global size', async () => {
    settings.scope = 'project';
    settings.scopeSettings = { [SettingKey.FONT_SIZE]: 12 };
    render(<FontSizeRow />);
    expect(names()).toHaveLength(4);
    fireEvent.change(select(), { target: { value: 'inherit' } });
    await waitFor(() => expect(settings.resetToGlobal).toHaveBeenCalledWith(SettingKey.FONT_SIZE, { throwOnError: true }));
  });
});
