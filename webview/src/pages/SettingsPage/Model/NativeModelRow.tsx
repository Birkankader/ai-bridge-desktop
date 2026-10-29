import { useEffect, useState } from 'react';
import { useTranslation } from '@/i18n';
import { SettingRow } from '../common';
import { useNativeProvider } from './useNativeProvider';

export function NativeModelRow() {
  const { t } = useTranslation('settings');
  const { data, update } = useNativeProvider();
  const [draft, setDraft] = useState('');
  const [error, setError] = useState(false);
  useEffect(() => { setDraft(data?.model ?? ''); }, [data?.model]);
  return <SettingRow label={t('native.model')} description={t('native.modelDescription')}>
    <div><input aria-label={t('native.model')} value={draft}
      className="rounded border border-border-default bg-surface-overlay px-3 py-1.5 text-sm"
      onChange={event => setDraft(event.target.value)} onBlur={() => {
        if (!data || draft === data.model) return;
        setError(false); void update({ model: draft }).catch(() => setError(true));
      }} />{error && <p role="alert" className="text-xs text-state-error-fg">{t('native.saveError')}</p>}</div>
  </SettingRow>;
}
