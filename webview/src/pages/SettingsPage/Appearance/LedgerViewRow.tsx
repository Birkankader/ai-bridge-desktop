import { useId } from 'react';
import { SettingRow } from '../common';
import { SettingSaveStatus } from '../common/SettingSaveStatus';
import { useSavedSetting } from '../common/useSavedSetting';
import { useSaveSetting } from '../common/useSaveSetting';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { RadioCard } from './RadioCard';

/** Two messages of a chat as each layout draws them: a bubble and its reply, or lines beside their time. */
function LayoutPicture({ ledger }: { ledger: boolean }) {
  return (
    <span aria-hidden="true" className="flex aspect-[2/1] flex-col justify-center gap-2 border-b border-border-default px-3">
      {['09:41', '09:42'].map((time, index) => (
        <span key={time} className="flex h-4 items-center gap-2">
          {ledger && <span className="border-e border-border-default pe-2 font-mono text-caption text-text-secondary">{time}</span>}
          <span className={`h-2 rounded bg-text-secondary/40 ${ledger ? 'flex-1' : index ? 'w-3/4' : 'ms-auto w-1/2'}`} />
        </span>
      ))}
    </span>
  );
}

/**
 * The Ledger view (`ledgerView`): the redesigned interface (styles/ledger/), in which each record of
 * a chat stands beside its number and time in a margin. Off until the person picks it; the same
 * row stays in both interfaces, so picking the other card brings the classic one back. Global only:
 * a project file never switches the person's interface.
 */
export function LedgerViewRow() {
  const group = useId();
  const { t } = useTranslation('settings');
  const { settings } = useSettings();
  const save = useSaveSetting();
  const label = t('appearance.ledgerView.label');
  const choice = useSavedSetting(settings[SettingKey.LEDGER_VIEW] === true,
    (ledger) => save(SettingKey.LEDGER_VIEW, ledger), label);

  return (
    <SettingRow stacked label={label} description={t('appearance.ledgerView.description')}>
      <fieldset aria-busy={choice.state === 'saving'} className="m-0 min-w-0 border-0 p-0">
        <legend className="sr-only">{label}</legend>
        <div className="grid max-w-xs grid-cols-2 gap-2">
          {(['classic', 'ledger'] as const).map((layout) => {
            const ledger = layout === 'ledger';
            return (
              <RadioCard key={layout} name={group} value={layout} label={t(`appearance.ledgerView.${layout}`)}
                checked={choice.value === ledger} onChoose={() => choice.change(ledger)}>
                <LayoutPicture ledger={ledger} />
              </RadioCard>
            );
          })}
        </div>
      </fieldset>
      <SettingSaveStatus state={choice.state} label={label} onRetry={choice.flush} />
    </SettingRow>
  );
}
