import { useSettingsOrNull } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';

/**
 * Whether the window is in the Ledger view (`ledgerView`, styles/ledger/). Most of the view is its
 * stylesheet; a component asks this only where the ledger draws something the classic interface does
 * not have (a step's verb, a margin of coordinates, a shortcut beside a button), so the classic
 * markup stays exactly as it was while the view is off. No settings provider means the classic view.
 */
export function useLedgerView(): boolean {
  return useSettingsOrNull()?.settings[SettingKey.LEDGER_VIEW] === true;
}
