import { useEffect, useState } from 'react';
import { useTranslation } from '@/i18n';
import { SettingRow, SettingSaveStatus } from '../common';
import { useNativeProvider } from './useNativeProvider';
import { useProviderSave } from './useProviderSave';

export function NativeBudgetRow() {
  const { t } = useTranslation('settings');
  const { data } = useNativeProvider();
  const save = useProviderSave();
  const [draft, setDraft] = useState('100');
  const [error, setError] = useState(false);
  useEffect(() => { setDraft(String(data?.requestBudget ?? 100)); }, [data?.requestBudget]);
  return <SettingRow label={t('native.requestBudget')} description={t('native.requestBudgetDescription')}>
    <div><input aria-label={t('native.requestBudget')} type="number" min={1} max={300} value={draft}
      className="w-24 rounded border border-border-default bg-surface-overlay px-3 py-1.5 text-sm"
      onChange={event => setDraft(event.target.value)} onBlur={() => {
        const next = Number(draft);
        if (!data || next === data.requestBudget) { setError(false); return; }
        if (!Number.isInteger(next) || next < 1 || next > 300) { setError(true); return; }
        setError(false);
        void save.save({ requestBudget: next });
      }} />{error && <p role="alert" className="text-xs text-state-error-fg">{t('native.requestBudgetError')}</p>}
      <SettingSaveStatus state={save.state} detail={save.detail} label={t('native.requestBudget')} onRetry={save.retry} /></div>
  </SettingRow>;
}
