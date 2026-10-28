import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { _resetRuntimeCache } from '@/config/environment';
import { OpenSettingsMode, SettingKey } from '@/types/settings';

/**
 * "Open Settings as" stores overlay or new-tab. Those are the settings page of
 * this window and a window of its own, and the row says so.
 */

const updateSettingWithScope = vi.fn().mockResolvedValue(undefined);
let mode: OpenSettingsMode;

vi.mock('@/contexts/SettingsContext', () => {
  const current = () => ({
    settings: { [SettingKey.OPEN_SETTINGS_AS]: mode },
    updateSettingWithScope,
    scope: 'global',
    overrides: [] as string[],
  });
  return { useSettings: current, useSettingsOrNull: current };
});
vi.mock('@/contexts/ClaudeSettingsContext', () => ({ useClaudeSettingsOrNull: () => null }));

import { OpenSettingsRow } from '../OpenSettingsRow';

const markers = () => window as unknown as { __TAURI_INTERNALS__?: unknown };
const toDesktop = () => { markers().__TAURI_INTERNALS__ = {}; _resetRuntimeCache(); };

beforeEach(() => {
  mode = OpenSettingsMode.OVERLAY;
  updateSettingWithScope.mockClear();
  delete markers().__TAURI_INTERNALS__;
  _resetRuntimeCache();
});
afterEach(() => {
  cleanup();
  delete markers().__TAURI_INTERNALS__;
  _resetRuntimeCache();
});

// The chosen option carries a check mark after its label.
const optionLabels = () => screen.getAllByRole('option').map((option) => (option.textContent ?? '').replace('✓', ''));

describe('OpenSettingsRow', () => {
  it('says this window and a new window in the desktop app', () => {
    toDesktop();
    render(<OpenSettingsRow />);
    expect(screen.getByText('Show Settings in this window or in a new window.')).toBeInTheDocument();
    expect(screen.queryByText(/overlay|new tab/i)).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Open Settings as' }));
    expect(optionLabels()).toEqual(['In this window', 'In a new window']);
  });

  it('still stores the same two values from the relabelled options', () => {
    toDesktop();
    render(<OpenSettingsRow />);

    fireEvent.click(screen.getByRole('button', { name: 'Open Settings as' }));
    fireEvent.click(screen.getByRole('option', { name: 'In a new window' }));

    expect(updateSettingWithScope).toHaveBeenCalledWith(SettingKey.OPEN_SETTINGS_AS, OpenSettingsMode.NEW_TAB, 'global');
  });

  it('shows the saved choice under its desktop wording', () => {
    toDesktop();
    mode = OpenSettingsMode.NEW_TAB;
    render(<OpenSettingsRow />);
    expect(screen.getByRole('button', { name: 'Open Settings as' })).toHaveTextContent('In a new window');
  });
});
