import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import { SettingKey } from '@/types/settings';

let settings: Record<string, unknown>;
const save = vi.fn();
vi.mock('@/contexts/SettingsContext', () => ({ useSettings: () => ({ settings }) }));
vi.mock('../../common/useSaveSetting', () => ({ useSaveSetting: () => save }));

import { KeepScreenAwakeRow } from '../KeepScreenAwakeRow';

beforeEach(() => {
  settings = {};
  save.mockReset();
  save.mockResolvedValue(undefined);
});

describe('keeping the screen awake', () => {
  it('is off until the user turns it on, and for a value that is not true', () => {
    const { unmount } = render(<KeepScreenAwakeRow />);
    expect(screen.getByRole('switch', { name: 'Keep the screen on and unlocked' })).toHaveAttribute('aria-checked', 'false');
    unmount();
    settings = { [SettingKey.KEEP_SCREEN_AWAKE]: 'yes' };
    render(<KeepScreenAwakeRow />);
    expect(screen.getByRole('switch')).toHaveAttribute('aria-checked', 'false');
  });

  it('shows the saved choice and saves a change when switched, with no button', () => {
    settings = { [SettingKey.KEEP_SCREEN_AWAKE]: true };
    render(<KeepScreenAwakeRow />);
    const toggle = screen.getByRole('switch', { name: 'Keep the screen on and unlocked' });
    expect(toggle).toHaveAttribute('aria-checked', 'true');
    fireEvent.click(toggle);
    expect(save).toHaveBeenCalledWith(SettingKey.KEEP_SCREEN_AWAKE, false);
    expect(screen.queryByRole('button')).toBeNull();
  });
});
