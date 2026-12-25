import { useEffect, useState } from 'react';
import { useTranslation } from '@/i18n';
import { SettingRow, SettingSaveStatus } from '../common';
import { perProfile, useShownProfile } from './useShownProfile';
import { useProviderSave } from './useProviderSave';

const MIN = 16_000;
const MAX = 2_000_000;

/** The working budget: where the automatic summary starts at the latest. Empty means the core's default. */
export const NativeCompactAtRow = perProfile(function NativeCompactAtRow() {
  const { t } = useTranslation('settings');
  const { data } = useShownProfile();
  const save = useProviderSave();
  const [draft, setDraft] = useState('');
  const [error, setError] = useState(false);
  useEffect(() => { setDraft(data?.compactAt ? String(data.compactAt) : ''); }, [data?.compactAt]);
  const effective = data?.effectiveCompactAt;
  return <SettingRow label={t('native.compactAt')} description={t('native.compactAtDescription')}>
    <div className="flex flex-col items-end"><input aria-label={t('native.compactAt')} type="number" min={MIN} max={MAX} step={1000} value={draft}
      placeholder={effective ? String(effective) : ''}
      className="w-40 rounded border border-border-control bg-surface-overlay px-3 py-1.5 text-sm"
      onChange={event => setDraft(event.target.value)} onBlur={() => {
        const next = draft.trim() === '' ? null : Number(draft);
        if (next !== null && (!Number.isInteger(next) || next < MIN || next > MAX)) {
          setError(true); return;
        }
        setError(false);
        if (!data || next === (data.compactAt ?? null)) return;
        void save.save({ compactAt: next });
      }} />{error && <p role="alert" className="text-xs text-state-error-fg">{t('native.compactAtError')}</p>}
      {effective && <p className="mt-1 text-xs text-text-tertiary">
        {t(data?.compactAt ? 'native.compactAtMine' : 'native.compactAtDefault', { tokens: effective.toLocaleString() })}
      </p>}
      <SettingSaveStatus state={save.state} detail={save.detail} label={t('native.compactAt')} onRetry={save.retry} /></div>
  </SettingRow>;
});
