import { useState } from 'react';
import { useTranslation } from '@/i18n';
import { SettingRow } from '../common';
import { useNativeProvider } from './useNativeProvider';

export function NativeProviderTestRow() {
  const { t } = useTranslation('settings');
  const { data, test } = useNativeProvider();
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState('');
  const run = async () => {
    setBusy(true); setMessage('');
    try { const result = await test(); setMessage(result.message); }
    catch { setMessage(t('native.testError')); } finally { setBusy(false); }
  };
  return <SettingRow label={t('native.test')} description={t('native.testDescription')}>
    <div><button type="button" disabled={busy || !data?.endpoint || !data.model} onClick={() => void run()}
      className="rounded border border-border-default px-3 py-1.5 text-sm disabled:opacity-45">{busy ? t('native.testing') : t('native.test')}</button>
      {message && <p role="status" className="mt-1 text-xs text-text-secondary">{message}</p>}</div>
  </SettingRow>;
}
