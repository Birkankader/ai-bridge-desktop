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
    <SettingRow label={label} description={<>
      {t('appearance.ledgerView.description')}
      <span className="mt-2 flex flex-wrap gap-3 text-xs" aria-hidden="true">
        {[false, true].map(ledger => (
          <span key={String(ledger)} className="flex w-36 flex-col gap-1 rounded-md border border-border-default p-2">
            {ledger ? label : t('appearance.ledgerView.classic')}
            {['09:41', '09:42'].map((time, index) => (
              <span key={time} className="flex h-4 items-center gap-2">
                {ledger && <span className="font-mono text-text-secondary">0{index + 1} {time}</span>}
                <span className={`h-2 rounded bg-text-secondary/40 ${ledger ? 'flex-1' : index ? 'w-3/4' : 'ms-auto w-1/2'}`} />
              </span>
            ))}
          </span>
        ))}
      </span>
    </>}>
      <SavedToggle
        value={settings[SettingKey.LEDGER_VIEW] === true}
        onSave={(checked) => save(SettingKey.LEDGER_VIEW, checked)}
        label={label}
      />
    </SettingRow>
  );
}
