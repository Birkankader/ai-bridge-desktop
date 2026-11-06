import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import { SettingKey } from '@/types/settings';

let settings: Record<string, unknown>;
const save = vi.fn();
vi.mock('@/contexts/SettingsContext', () => ({ useSettings: () => ({ settings }) }));
vi.mock('../../common/useSaveSetting', () => ({ useSaveSetting: () => save }));

import { KeepAwakeRow } from '../KeepAwakeRow';

beforeEach(() => {
  settings = {};
  save.mockReset();
});

describe('keeping the computer awake', () => {
  it('is on while an agent works until the user says otherwise, and for a value it does not know', () => {
    const { unmount } = render(<KeepAwakeRow />);
    expect(screen.getByRole('combobox', { name: 'Keep the computer awake' })).toHaveValue('whileWorking');
    unmount();
    settings = { [SettingKey.KEEP_AWAKE]: 'always' };
    render(<KeepAwakeRow />);
    expect(screen.getByRole('combobox')).toHaveValue('whileWorking');
  });

  it('offers the three choices and saves one when it is chosen, with no button', () => {
    render(<KeepAwakeRow />);
    expect(screen.getAllByRole('option').map((option) => option.textContent)).toEqual([
      'While an agent works',
      'While AI Bridge is open',
      'Never',
    ]);
    fireEvent.change(screen.getByRole('combobox'), { target: { value: 'whileOpen' } });
    expect(save).toHaveBeenCalledWith(SettingKey.KEEP_AWAKE, 'whileOpen');
    expect(screen.queryByRole('button')).toBeNull();
  });
});
