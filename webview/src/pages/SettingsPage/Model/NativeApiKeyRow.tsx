import { useState } from 'react';
import { useTranslation } from '@/i18n';
import { SettingRow } from '../common';
import { useNativeProvider } from './useNativeProvider';

export function NativeApiKeyRow() {
  const { t } = useTranslation('settings');
  const { data, update } = useNativeProvider();
  const [draft, setDraft] = useState('');
  const [error, setError] = useState(false);
  const commit = async (apiKey: string | null) => {
    setError(false); setDraft('');
    try { await update({ apiKey }); } catch { setError(true); }
  };
  return <SettingRow label={t('native.apiKey')} description={t('native.apiKeyDescription')}>
    <div className="space-y-1"><div className="flex gap-2">
      <input type="password" autoComplete="new-password" aria-label={t('native.apiKey')} value={draft}
        placeholder={data?.hasApiKey ? t('native.keyStored') : t('native.keyMissing')}
        className="rounded border border-border-default bg-surface-overlay px-3 py-1.5 text-sm"
        onChange={event => setDraft(event.target.value)} onBlur={() => { if (draft) void commit(draft); }} />
      <button type="button" disabled={!data?.hasApiKey} onClick={() => void commit(null)}
        className="rounded border border-border-default px-2 py-1 text-xs disabled:opacity-45">{t('native.clearKey')}</button>
    </div><p className="text-xs text-text-tertiary">{data?.credentialSource === 'environment'
      ? t('native.environmentKey', { variable: data.environmentVariable ?? '' }) : data?.hasApiKey ? t('native.keyStored') : t('native.keyMissing')}</p>
    {error && <p role="alert" className="text-xs text-state-error-fg">{t('native.saveError')}</p>}</div>
  </SettingRow>;
}
