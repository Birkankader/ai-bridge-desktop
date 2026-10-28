import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen } from '@testing-library/react';
import { SettingKey, OPEN_FILES_WITH_CUSTOM_VALUE } from '@/types/settings';

const updateSettingMock = vi.fn();
let mockSettings: Record<string, unknown> = {};
const sendMock = vi.fn();

vi.mock('@/contexts/SettingsContext', () => ({
  // Rows read project-override info through this; null = nothing overridden.
  useSettingsOrNull: () => null,
  useSettings: () => ({
    settings: mockSettings,
    updateSetting: updateSettingMock,
  }),
}));

vi.mock('@/hooks/useBridge', () => ({
  useBridge: () => ({ send: sendMock }),
}));

import { OpenFilesWithRow } from '../OpenFilesWithRow';

beforeEach(() => {
  updateSettingMock.mockReset();
  sendMock.mockReset();
  sendMock.mockResolvedValue({
    editors: [{ id: 'webstorm', name: 'WebStorm', path: '/Applications/WebStorm.app' }],
  });
  mockSettings = {
    [SettingKey.OPEN_FILES_WITH]: null,
    [SettingKey.OPEN_FILES_WITH_CUSTOM]: null,
  };
});

describe('OpenFilesWithRow (CLI)', () => {
  it('shows a picker with system default + detected editors', async () => {
    render(<OpenFilesWithRow />);

    expect(await screen.findByText('System default')).toBeInTheDocument();
    expect(sendMock).toHaveBeenCalled();
  });

  it('shows the custom Path/Arguments inputs when openFilesWith is $custom', async () => {
    mockSettings = {
      [SettingKey.OPEN_FILES_WITH]: OPEN_FILES_WITH_CUSTOM_VALUE,
      [SettingKey.OPEN_FILES_WITH_CUSTOM]: { path: '', arguments: '%TARGET_PATH%' },
    };
    render(<OpenFilesWithRow />);

    // Arguments input is pre-filled with the target-path token.
    expect(await screen.findByDisplayValue('%TARGET_PATH%')).toBeInTheDocument();
  });
});
