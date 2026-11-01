import { useEffect, useRef, useState } from 'react';
import { useTranslation } from '@/i18n';
import { SettingRow, TestConnectionButton } from '../common';
import { useNativeProvider } from './useNativeProvider';

export function NativeProviderTestRow() {
  const { t } = useTranslation('settings');
  const { data, dataUpdatedAt, test } = useNativeProvider();
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState('');
  // A result belongs to the profile it was tested against. `dataUpdatedAt` is
  // the non-secret revision: any save (including rotating a stored key that
  // leaves every visible field unchanged) advances it, so the old result is
  // dropped. A response that arrives after its revision is gone is discarded.
  const revision = useRef(dataUpdatedAt);
  revision.current = dataUpdatedAt;
  useEffect(() => { setMessage(''); }, [dataUpdatedAt]);
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);

  const run = async () => {
    const requestedAt = dataUpdatedAt;
    setBusy(true); setMessage('');
    try {
      const result = await test();
      if (mounted.current && revision.current === requestedAt) setMessage(result.message);
    } catch {
      if (mounted.current && revision.current === requestedAt) setMessage(t('native.testError'));
    } finally {
      if (mounted.current) setBusy(false);
    }
  };
  // A button that cannot be pressed says what it is waiting for.
  const missing = !data?.endpoint ? t('native.testNeedsEndpoint') : !data.model ? t('native.testNeedsModel') : null;
  return <SettingRow label={t('native.test')} description={t('native.testDescription')}>
    <div><TestConnectionButton
      label={t('native.test')} busyLabel={t('native.testing')} busy={busy}
      disabled={missing !== null} onClick={() => void run()} />
      {missing && <p className="mt-1 text-xs text-text-tertiary">{missing}</p>}
      {message && <p role="status" className="mt-1 text-xs text-text-secondary">{message}</p>}</div>
  </SettingRow>;
}
