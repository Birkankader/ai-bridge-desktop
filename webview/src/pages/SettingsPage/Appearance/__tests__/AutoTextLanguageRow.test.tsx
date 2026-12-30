import { beforeEach, describe, expect, it, vi } from 'vitest';
import { render, screen } from '@testing-library/react';
import { SettingKey } from '@/types/settings';

let settings: Record<string, unknown>;
const save = vi.fn();
vi.mock('@/contexts/SettingsContext', () => ({ useSettings: () => ({ settings }) }));
vi.mock('../../common/useSaveSetting', () => ({ useSaveSetting: () => save }));

import { AutoTextLanguageRow } from '../AutoTextLanguageRow';
import { chooseValue, offeredOptions } from '@/components/Select/__tests__/choose';

beforeEach(() => {
  settings = {};
  save.mockReset();
});

describe('the language of what the app writes by itself', () => {
  it('is Turkish until the user says otherwise, also under an English interface', () => {
    settings = { [SettingKey.UI_LANGUAGE]: 'english' };
    const { unmount } = render(<AutoTextLanguageRow />);
    expect(screen.getByRole('combobox', { name: 'Language of automatic texts' })).toHaveValue('turkish');
    unmount();
    settings = { [SettingKey.AUTO_TEXT_LANGUAGE]: 'english' };
    render(<AutoTextLanguageRow />);
    expect(screen.getByRole('combobox')).toHaveValue('english');
  });

  it('offers both languages and saves the chosen one', () => {
    render(<AutoTextLanguageRow />);
    expect(offeredOptions(screen.getByRole('combobox')).map((option) => option.label)).toEqual(['English', 'Türkçe']);
    chooseValue(screen.getByRole('combobox'), 'english');
    expect(save).toHaveBeenCalledWith(SettingKey.AUTO_TEXT_LANGUAGE, 'english');
  });
});
