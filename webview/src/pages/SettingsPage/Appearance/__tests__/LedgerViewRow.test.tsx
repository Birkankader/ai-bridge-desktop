import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { SettingKey, type SettingsState } from '@/types/settings';
import { LedgerViewRow } from '../LedgerViewRow';

const panel = {
  settings: {} as Partial<SettingsState>,
  scopeSettings: {} as Partial<SettingsState>,
  scope: 'global',
  updateSettingWithScope: vi.fn(),
};
vi.mock('@/contexts/SettingsContext', () => ({ useSettings: () => panel, useSettingsOrNull: () => panel }));

const card = (name: string) => screen.getByRole('radio', { name });

beforeEach(() => {
  panel.settings = { [SettingKey.LEDGER_VIEW]: false };
  panel.scopeSettings = {};
  panel.scope = 'global';
  panel.updateSettingWithScope.mockReset().mockResolvedValue(undefined);
});

describe('the two chat layouts', () => {
  it('are one choice, and picking the other card saves it', async () => {
    render(<LedgerViewRow />);
    expect(screen.getByRole('group', { name: 'Chat layout' })).toContainElement(card('Classic'));
    expect(card('Classic')).toBeChecked();
    expect(card('Ledger')).not.toBeChecked();

    fireEvent.click(card('Ledger'));
    expect(card('Ledger')).toBeChecked();
    expect(panel.updateSettingWithScope).toHaveBeenCalledWith(SettingKey.LEDGER_VIEW, true, 'global', { throwOnError: true });
    await screen.findByText('Saved');

    fireEvent.click(card('Classic'));
    expect(panel.updateSettingWithScope).toHaveBeenLastCalledWith(SettingKey.LEDGER_VIEW, false, 'global', { throwOnError: true });
    await screen.findByText('Saved');
  });

  it('show and take the person’s own choice on the project tab too, where the project’s file has none', () => {
    panel.scope = 'project';
    panel.settings = { [SettingKey.LEDGER_VIEW]: true };
    render(<LedgerViewRow />);
    expect(card('Ledger')).toBeChecked();
    expect(card('Classic')).toBeEnabled();
    fireEvent.click(card('Classic'));
    expect(panel.updateSettingWithScope).toHaveBeenCalledWith(SettingKey.LEDGER_VIEW, false, 'project', { throwOnError: true });
  });

  it('keep a choice that could not be saved, with a way to try again', async () => {
    panel.updateSettingWithScope.mockRejectedValueOnce(new Error('disk full'));
    render(<LedgerViewRow />);
    fireEvent.click(card('Ledger'));
    fireEvent.click(await screen.findByRole('button', { name: /Retry/ }));
    expect(card('Ledger')).toBeChecked();
    await waitFor(() => expect(panel.updateSettingWithScope).toHaveBeenCalledTimes(2));
    await screen.findByText('Saved');
  });
});
