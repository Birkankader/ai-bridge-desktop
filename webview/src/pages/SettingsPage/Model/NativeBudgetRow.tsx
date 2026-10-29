import { useEffect, useState } from 'react';
import { useTranslation } from '@/i18n';
import { SettingRow } from '../common';
import { useNativeProvider } from './useNativeProvider';

export function NativeBudgetRow() {
  const { t } = useTranslation('settings');
  const { data, update } = useNativeProvider();
  const [draft, setDraft] = useState('100');
  const [error, setError] = useState(false);
  useEffect(() => { setDraft(String(data?.requestBudget ?? 100)); }, [data?.requestBudget]);
  return <SettingRow label={t('native.requestBudget')} description={t('native.requestBudgetDescription')}>
    <div><input aria-label={t('native.requestBudget')} type="number" min={1} max={300} value={draft}
      className="w-24 rounded border border-border-default bg-surface-overlay px-3 py-1.5 text-sm"
      onChange={event => setDraft(event.target.value)} onBlur={() => {
        const next = Number(draft);
        if (!data || next === data.requestBudget || !Number.isInteger(next) || next < 1 || next > 300) {
          if (!Number.isInteger(next) || next < 1 || next > 300) setError(true);
          return;
        }
        setError(false); void update({ requestBudget: next }).catch(() => setError(true));
      }} />{error && <p role="alert" className="text-xs text-state-error-fg">{t('native.requestBudgetError')}</p>}</div>
  </SettingRow>;
}
