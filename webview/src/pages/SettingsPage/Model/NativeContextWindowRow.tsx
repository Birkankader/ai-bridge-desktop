import { useEffect, useState } from 'react';
import { useTranslation } from '@/i18n';
import { SettingRow, SettingSaveStatus } from '../common';
import { useNativeProvider } from './useNativeProvider';
import { useProviderSave } from './useProviderSave';

export function NativeContextWindowRow() {
  const { t } = useTranslation('settings');
  const { data } = useNativeProvider();
  const save = useProviderSave();
  const [draft, setDraft] = useState('');
  const [error, setError] = useState(false);
  useEffect(() => { setDraft(data?.contextWindow ? String(data.contextWindow) : ''); }, [data?.contextWindow]);
  return <SettingRow label={t('native.contextWindow')} description={t('native.contextWindowDescription')}>
    <div><input aria-label={t('native.contextWindow')} type="number" min={1} max={2000000} value={draft}
      placeholder={t('native.contextWindowUnknown')}
      className="w-40 rounded border border-border-default bg-surface-overlay px-3 py-1.5 text-sm"
      onChange={event => setDraft(event.target.value)} onBlur={() => {
        const next = draft.trim() === '' ? null : Number(draft);
        if (next !== null && (!Number.isInteger(next) || next < 1 || next > 2_000_000)) {
          setError(true); return;
        }
        if (!data || next === (data.contextWindow ?? null)) { setError(false); return; }
        setError(false);
        void save.save({ contextWindow: next });
      }} />{error && <p role="alert" className="text-xs text-state-error-fg">{t('native.contextWindowError')}</p>}
      <SettingSaveStatus state={save.state} detail={save.detail} label={t('native.contextWindow')} onRetry={save.retry} /></div>
  </SettingRow>;
}
