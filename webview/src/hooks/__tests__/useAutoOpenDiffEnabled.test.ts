/**
 * Whether the review opens by itself, and where that answer is read from (#359).
 *
 * The distinction these pin: `settings` is the effective value, `scopeSettings`
 * answers "what is written at this level" and is a settings-screen concern.
 * Nothing that decides behaviour may read the latter.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { renderHook } from '@testing-library/react';
import { SettingKey } from '@/types/settings';

const settings = vi.fn();
const scopeSettings = vi.fn();
vi.mock('@/contexts/SettingsContext', () => ({
  useSettings: () => ({
    settings: settings(),
    scopeSettings: scopeSettings(),
  }),
}));

import { useAutoOpenDiffEnabled } from '../useAutoOpenDiffEnabled';

const autoOpen = () => renderHook(() => useAutoOpenDiffEnabled()).result.current;

beforeEach(() => {
  settings.mockReturnValue({});
  scopeSettings.mockReturnValue({});
});

describe('useAutoOpenDiffEnabled', () => {
  /**
   * This one has to agree with the host's own check, which merges. They open
   * the review on mutually exclusive occasions, so disagreeing means either two
   * reviews or none.
   */
  it('reads the merged value, so a project can turn it off', () => {
    settings.mockReturnValue({ [SettingKey.AUTO_OPEN_DIFF_ON_PERMISSION]: false });
    scopeSettings.mockReturnValue({});

    expect(autoOpen()).toBe(false);
  });

  it('treats an unset value as on', () => {
    expect(autoOpen()).toBe(true);
  });
});
