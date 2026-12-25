import { useEffect, useState } from 'react';
import { useTranslation } from '@/i18n';
import type { VoiceConfig } from '@/pages/VoiceControlPage/types';
import { SettingRow } from '../common';
import { AboutRow, OnComputer } from './VoiceSetting';

interface AmountFieldProps {
  /** 0 is drawn as an empty field: nothing was given. */
  value: number;
  ariaLabel: string;
  placeholder?: string;
  onSave: (value: number) => void;
}

/** An amount of money, saved when the user leaves it or presses Enter. A comma is a decimal point too. */
function AmountField({ value, ariaLabel, placeholder, onSave }: AmountFieldProps) {
  const { i18n } = useTranslation('voice');
  const shown = value === 0 ? '' : value.toLocaleString(i18n.language, { useGrouping: false, maximumFractionDigits: 6 });
  const [draft, setDraft] = useState(shown);
  useEffect(() => setDraft(shown), [shown]);
  const commit = () => {
    const amount = Number(draft.trim().replace(',', '.'));
    if (!Number.isFinite(amount) || amount < 0) setDraft(shown);
    else if (amount !== value) onSave(amount);
  };
  return (
    <input type="text" inputMode="decimal" dir="ltr" value={draft} aria-label={ariaLabel} placeholder={placeholder} maxLength={12}
      className="w-24 rounded border border-border-control bg-surface-overlay px-3 py-1.5 text-sm text-text-primary"
      onChange={event => setDraft(event.target.value)} onBlur={commit}
      onKeyDown={event => { if (event.key === 'Enter' && !event.nativeEvent.isComposing) commit(); }} />
  );
}

interface Props {
  config: VoiceConfig;
  /** What the model cost since the bar opened; null while there is no price or no bar. */
  cost: number | null;
  set: (patch: Partial<VoiceConfig>) => void;
  /** Why the last choice could not be saved. */
  problem?: string;
}

/** A limit in money. The app knows no prices, so the user types what a million tokens cost. */
export function VoiceCostFields({ config, cost, set, problem }: Props) {
  const { t, i18n } = useTranslation('voice');
  const { priceRead, priceWritten, costLimit } = config;
  // Without a price nothing can be measured, so the limit goes with the last one.
  const price = (patch: Pick<VoiceConfig, 'priceRead'> | Pick<VoiceConfig, 'priceWritten'>) => {
    const next = { priceRead, priceWritten, ...patch };
    set(next.priceRead === 0 && next.priceWritten === 0 ? { ...patch, costLimit: 0 } : patch);
  };
  const spent = cost === null || cost === 0 ? ''
    : ` ${t('settings.costUsed', { cost: cost.toLocaleString(i18n.language, { maximumSignificantDigits: 3 }) })}`;
  return (
    <OnComputer>
      <SettingRow label={t('settings.price')} description={<AboutRow problem={problem}>{t('settings.priceHint')}</AboutRow>}>
        <div className="flex items-center gap-2 text-sm text-text-secondary">
          <span aria-hidden>{t('settings.priceReadShort')}</span>
          <AmountField value={priceRead} ariaLabel={t('settings.priceRead')} onSave={value => price({ priceRead: value })} />
          <span aria-hidden className="ms-2">{t('settings.priceWrittenShort')}</span>
          <AmountField value={priceWritten} ariaLabel={t('settings.priceWritten')} onSave={value => price({ priceWritten: value })} />
        </div>
      </SettingRow>
      {(priceRead > 0 || priceWritten > 0) && (
        <SettingRow label={t('settings.costLimit')} description={`${t('settings.costLimitHint')}${spent}`}>
          <AmountField value={costLimit} ariaLabel={t('settings.costLimit')} placeholder={t('settings.tokenLimitNone')}
            onSave={value => set({ costLimit: value })} />
        </SettingRow>
      )}
    </OnComputer>
  );
}
