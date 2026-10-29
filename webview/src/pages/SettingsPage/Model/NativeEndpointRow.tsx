import { useEffect, useState } from 'react';
import { useTranslation } from '@/i18n';
import { SettingRow } from '../common';
import { useNativeProvider } from './useNativeProvider';

export function NativeEndpointRow() {
  const { t } = useTranslation('settings');
  const { data, update } = useNativeProvider();
  const [draft, setDraft] = useState('');
  const [error, setError] = useState(false);
  useEffect(() => { setDraft(data?.endpoint ?? ''); }, [data?.endpoint]);
  return <SettingRow label={t('native.endpoint')} description={t('native.endpointDescription')}>
    <div className="w-full max-w-md"><input type="url" aria-label={t('native.endpoint')} value={draft}
      className="w-full rounded border border-border-default bg-surface-overlay px-3 py-1.5 text-sm"
      onChange={event => setDraft(event.target.value)} onBlur={() => {
        if (!data || draft === data.endpoint) return;
        setError(false); void update({ endpoint: draft }).catch(() => setError(true));
      }} />{error && <p role="alert" className="text-xs text-state-error-fg">{t('native.saveError')}</p>}</div>
  </SettingRow>;
}
