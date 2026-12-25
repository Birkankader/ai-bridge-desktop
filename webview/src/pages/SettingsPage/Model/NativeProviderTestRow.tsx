import { useEffect, useRef, useState } from 'react';
import { useTranslation } from '@/i18n';
import { SettingRow, TestConnectionButton } from '../common';
import { perProfile, useShownProfile } from './useShownProfile';

export const NativeProviderTestRow = perProfile(function NativeProviderTestRow() {
  const { t } = useTranslation('settings');
  const { data, dataUpdatedAt, test } = useShownProfile();
  const [busy, setBusy] = useState(false);
  const [answer, setAnswer] = useState<{ text: string; failed: boolean } | null>(null);
  // A result belongs to the profile it was tested against. `dataUpdatedAt` is
  // the non-secret revision: any save (including rotating a stored key that
  // leaves every visible field unchanged) advances it, so the old result is
  // dropped. A response that arrives after its revision is gone is discarded.
  const revision = useRef(dataUpdatedAt);
  revision.current = dataUpdatedAt;
  useEffect(() => { setAnswer(null); }, [dataUpdatedAt]);
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);

  const run = async () => {
    const requestedAt = dataUpdatedAt;
    const show = (text: string, failed: boolean) => {
      if (mounted.current && revision.current === requestedAt) setAnswer({ text, failed });
    };
    setBusy(true); setAnswer(null);
    try {
      const result = await test();
      // The core answers a test that failed too, with the provider's own reason.
      if (result.status === 'ok') show(t('native.testPassed'), false);
      else show(result.message, true);
    } catch {
      show(t('native.testError'), true);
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
      {answer && <p role={answer.failed ? 'alert' : 'status'}
        className={`mt-1 text-xs ${answer.failed ? 'text-state-error-fg' : 'text-text-secondary'}`}>{answer.text}</p>}</div>
  </SettingRow>;
});
