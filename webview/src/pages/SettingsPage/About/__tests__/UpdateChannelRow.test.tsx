import { beforeEach, describe, expect, it, vi } from 'vitest';
import { render, screen } from '@testing-library/react';
import { SettingKey } from '@/types/settings';

let settings: Record<string, unknown>;
const save = vi.fn();
vi.mock('@/contexts/SettingsContext', () => ({ useSettings: () => ({ settings }) }));
vi.mock('../../common/useSaveSetting', () => ({ useSaveSetting: () => save }));

import { UpdateChannelRow } from '../UpdateChannelRow';
import { chooseValue } from '@/components/Select/__tests__/choose';

beforeEach(() => {
  settings = {};
  save.mockReset();
});

describe('the update channel', () => {
  it('is stable until the user says otherwise, and for a value it does not know', () => {
    const { unmount } = render(<UpdateChannelRow />);
    expect(screen.getByRole('combobox')).toHaveValue('stable');
    unmount();
    settings = { [SettingKey.UPDATE_CHANNEL]: 'nightly' };
    render(<UpdateChannelRow />);
    expect(screen.getByRole('combobox')).toHaveValue('stable');
  });

  it('saves when it is chosen, with no button', () => {
    render(<UpdateChannelRow />);
    chooseValue(screen.getByRole('combobox'), 'beta');
    expect(save).toHaveBeenCalledWith(SettingKey.UPDATE_CHANNEL, 'beta');
    expect(screen.queryByRole('button')).toBeNull();
  });
});
