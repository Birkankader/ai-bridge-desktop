import { useEffect, useState, type FormEvent } from 'react';
import { useTranslation } from '@/i18n';
import { pairDevice, remoteDeviceName, type PairingRefusal } from '@/api/bridge/remoteSession';

/** The first thing a device with no key sees: where to get a code, and a box to type it into. */
export function RemotePairPage({
  pair = pairDevice,
  onPaired = () => window.location.reload(),
}: {
  pair?: typeof pairDevice;
  onPaired?: () => void;
}) {
  const { t } = useTranslation('settings');
  const [code, setCode] = useState('');
  const [busy, setBusy] = useState(false);
  const [refusal, setRefusal] = useState<PairingRefusal | null>(null);
  const [waitMs, setWaitMs] = useState(0);

  useEffect(() => {
    if (waitMs <= 0) return;
    const timer = setTimeout(() => setWaitMs((left) => Math.max(0, left - 250)), 250);
    return () => clearTimeout(timer);
  }, [waitMs]);

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (busy || waitMs > 0 || !code.trim()) return;
    setBusy(true);
    const answer = await pair(code.trim(), remoteDeviceName(navigator.userAgent));
    setBusy(false);
    if (!answer) {
      onPaired();
      return;
    }
    setRefusal(answer);
    setWaitMs(answer.retryAfterMs ?? 0);
    setCode('');
  };

  return (
    <div className="fixed inset-0 flex items-center justify-center bg-surface-base p-6 text-text-primary">
      <form onSubmit={(event) => void submit(event)} className="flex w-full max-w-sm flex-col gap-3">
        <h1 className="text-lg font-semibold">{t('remote.pair.title')}</h1>
        <p className="text-sm text-text-secondary">{t('remote.pair.description')}</p>
        <label className="flex flex-col gap-1 text-sm">
          {t('remote.pair.code')}
          <input
            value={code}
            onChange={(event) => setCode(event.target.value.toUpperCase())}
            autoFocus
            autoComplete="off"
            autoCapitalize="characters"
            spellCheck={false}
            placeholder="XXXX-XXXX"
            className="rounded-md border border-border-control bg-surface-raised px-3 py-2 text-center font-mono text-lg tracking-widest"
          />
        </label>
        {refusal && (
          <p role="alert" className="text-sm text-status-error">
            {t(`remote.pair.refused.${refusal.error}`, { attempts: refusal.attemptsLeft ?? 0 })}
          </p>
        )}
        <button
          type="submit"
          disabled={busy || waitMs > 0 || !code.trim()}
          className="rounded-md bg-accent-primary px-3 py-2 text-sm font-medium text-[var(--accent-primary-fg)] disabled:opacity-50"
        >
          {waitMs > 0 ? t('remote.pair.wait', { seconds: Math.ceil(waitMs / 1000) }) : t('remote.pair.submit')}
        </button>
      </form>
    </div>
  );
}
