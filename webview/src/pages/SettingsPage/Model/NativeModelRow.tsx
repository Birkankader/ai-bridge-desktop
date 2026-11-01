import { useEffect, useState } from 'react';
import { ArrowPathIcon } from '@heroicons/react/16/solid';
import { useTranslation } from '@/i18n';
import { SettingRow, SettingSaveStatus } from '../common';
import { useNativeProvider } from './useNativeProvider';
import { useProviderSave } from './useProviderSave';

/** The active profile's exact model ID, with an explicit listing from the provider's own endpoint. */
export function NativeModelRow() {
  const { t } = useTranslation('settings');
  const { data, models } = useNativeProvider();
  const save = useProviderSave();
  const [draft, setDraft] = useState('');
  const [listed, setListed] = useState<string[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  useEffect(() => { setDraft(data?.model ?? ''); }, [data?.model]);
  const refresh = async () => {
    if (!data?.id) return;
    setBusy(true);
    setError('');
    try {
      setListed(await models(data.id, true));
    } catch (failure) {
      setListed(null);
      setError(failure instanceof Error ? failure.message : String(failure));
    } finally {
      setBusy(false);
    }
  };
  return <SettingRow stacked label={t('native.model')} description={t('native.modelDescription')}>
    <div className="w-full">
      <div className="flex gap-2">
        <input aria-label={t('native.model')} value={draft} dir="ltr"
          className="min-w-0 flex-1 rounded border border-border-default bg-surface-overlay px-3 py-1.5 text-sm"
          onChange={event => setDraft(event.target.value)} onBlur={() => {
            if (!data || draft === data.model) return;
            void save.save({ model: draft });
          }} />
        <button type="button" disabled={busy || !data?.endpoint} onClick={() => void refresh()}
          className="inline-flex items-center gap-1 rounded border border-border-default px-2 py-1 text-xs disabled:opacity-45 focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus">
          <ArrowPathIcon className={`h-3.5 w-3.5 ${busy ? 'animate-spin' : ''}`} aria-hidden="true" />
          {busy ? t('native.refreshingModels') : t('native.refreshModels')}
        </button>
      </div>
      {error && <p role="alert" className="mt-1 text-xs text-state-error-fg">{error}</p>}
      {listed && listed.length > 0 && <ul className="m-0 mt-1 max-h-40 list-none overflow-y-auto p-0">
        {listed.map(model => (
          <li key={model}>
            <button type="button" dir="ltr"
              onClick={() => { setDraft(model); void save.save({ model }); }}
              className={`w-full rounded px-2 py-1 text-start text-xs hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus ${
                model === data?.model ? 'text-text-primary' : 'text-text-secondary'}`}>
              {model}
            </button>
          </li>
        ))}
      </ul>}
      <SettingSaveStatus state={save.state} detail={save.detail} label={t('native.model')} onRetry={save.retry} />
    </div>
  </SettingRow>;
}
