import { SettingRow } from '../common';
import { SavedToggle } from '../common/SavedToggle';
import { useSaveSetting } from '../common/useSaveSetting';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';

/**
 * The Ledger view (`ledgerView`): the redesigned interface (styles/ledger/), in which each record of
 * a chat stands beside its number and time in a margin. Off until the person turns it on; the same
 * row stays in both interfaces, so turning it off brings the classic one back. Global only, and
 * editable on either scope tab (SettingsContext saves it globally): a project file never switches
 * the person's interface, and the way back must never be read-only.
 */
export function LedgerViewRow() {
  const { t } = useTranslation('settings');
  const { settings } = useSettings();
  const save = useSaveSetting();
  const label = t('appearance.ledgerView.label');

  return (
    <SettingRow label={label} description={t('appearance.ledgerView.description')}>
      <SavedToggle
        value={settings[SettingKey.LEDGER_VIEW] === true}
        onSave={(checked) => save(SettingKey.LEDGER_VIEW, checked)}
        label={label}
      />
    </SettingRow>
  );
}
