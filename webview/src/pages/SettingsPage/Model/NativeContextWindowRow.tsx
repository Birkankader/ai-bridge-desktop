import { useEffect, useRef, useState } from 'react';
import { useTranslation } from '@/i18n';
import { SettingRow, SettingSaveStatus } from '../common';
import { perProfile, useShownProfile } from './useShownProfile';
import { useProviderSave } from './useProviderSave';

export const NativeContextWindowRow = perProfile(function NativeContextWindowRow() {
  const { t } = useTranslation('settings');
  const { data, models } = useShownProfile();
  const save = useProviderSave();
  const [draft, setDraft] = useState('');
  const [error, setError] = useState(false);
  useEffect(() => { setDraft(data?.contextWindow ? String(data.contextWindow) : ''); }, [data?.contextWindow]);
  // With no number of the user's, the gateway is asked once per endpoint; the core keeps the answer
  // and says nothing changed when it has none. A failure leaves the row as it was.
  const asked = useRef('');
  useEffect(() => {
    if (!data?.id || !data.endpoint || !data.hasApiKey || data.contextWindow) return;
    const target = `${data.id}|${data.endpoint}`;
    if (asked.current === target) return;
    asked.current = target;
    models(data.id).catch(() => {});
    // The ref keeps this to one question per endpoint.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [data?.id, data?.endpoint, data?.hasApiKey, data?.contextWindow]);
  const effective = data?.effectiveContextWindow;
  const source = data?.contextWindowSource;
  return <SettingRow label={t('native.contextWindow')} description={t('native.contextWindowDescription')}>
    <div className="flex flex-col items-end"><input aria-label={t('native.contextWindow')} type="number" min={1} max={2000000} value={draft}
      placeholder={effective ? String(effective) : t('native.contextWindowUnknown')}
      className="w-40 rounded border border-border-control bg-surface-overlay px-3 py-1.5 text-sm"
      onChange={event => setDraft(event.target.value)} onBlur={() => {
        const next = draft.trim() === '' ? null : Number(draft);
        if (next !== null && (!Number.isInteger(next) || next < 1 || next > 2_000_000)) {
          setError(true); return;
        }
        if (!data || next === (data.contextWindow ?? null)) { setError(false); return; }
        setError(false);
        void save.save({ contextWindow: next });
      }} />{error && <p role="alert" className="text-xs text-state-error-fg">{t('native.contextWindowError')}</p>}
      {effective && source && <p className="mt-1 text-xs text-text-tertiary">
        {t(`native.contextWindowSource.${source}`, { tokens: effective.toLocaleString() })}
      </p>}
      <SettingSaveStatus state={save.state} detail={save.detail} label={t('native.contextWindow')} onRetry={save.retry} /></div>
  </SettingRow>;
});
