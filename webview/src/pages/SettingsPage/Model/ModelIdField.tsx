import { useEffect, useState } from 'react';
import { ArrowPathIcon } from '@heroicons/react/16/solid';
import { useTranslation } from '@/i18n';
import { useNativeProvider } from './useNativeProvider';

interface Props {
  label: string;
  value: string;
  onSave: (model: string) => void;
}

/** An exact model ID, typed or picked from an explicit listing of the provider's own endpoint. */
export function ModelIdField({ label, value, onSave }: Props) {
  const { t } = useTranslation('settings');
  const { data, models } = useNativeProvider();
  const [draft, setDraft] = useState('');
  const [listed, setListed] = useState<string[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  useEffect(() => { setDraft(value); }, [value]);
  const refresh = async () => {
    if (!data?.id) return;
    setBusy(true);
    setError('');
    try {
      const result = await models(data.id, true);
      setListed(result.models);
      // A list the gateway could not give still offers the default; the reason stays beside it.
      setError(result.error ?? '');
    } catch (failure) {
      setListed(null);
      setError(failure instanceof Error ? failure.message : String(failure));
    } finally {
      setBusy(false);
    }
  };
  return <>
    <div className="flex gap-2">
      <input aria-label={label} value={draft} dir="ltr"
        className="min-w-0 flex-1 rounded border border-border-control bg-surface-overlay px-3 py-1.5 text-sm"
        onChange={event => setDraft(event.target.value)} onBlur={() => {
          if (!data || draft === value) return;
          onSave(draft);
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
            onClick={() => { setDraft(model); onSave(model); }}
            className={`w-full rounded px-2 py-1 text-start text-xs hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus ${
              model === value ? 'text-text-primary' : 'text-text-secondary'}`}>
            {model}
          </button>
        </li>
      ))}
    </ul>}
  </>;
}
