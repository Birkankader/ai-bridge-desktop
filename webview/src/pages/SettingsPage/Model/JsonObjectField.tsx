import { useEffect, useState } from 'react';
import { useTranslation } from '@/i18n';
import { SettingSaveStatus } from '../common';
import { useNativeProvider } from './useNativeProvider';
import { useProviderSave } from './useProviderSave';

interface JsonObjectFieldProps {
  field: 'headers' | 'extraBody';
  label: string;
  placeholder: string;
}

/**
 * One JSON object of the active profile, as plain text. Saved on blur; empty clears it. Only "is it
 * an object" is checked here: what the object may hold is the core's rule, and its reason is shown.
 */
export function JsonObjectField({ field, label, placeholder }: JsonObjectFieldProps) {
  const { t } = useTranslation('settings');
  const { data } = useNativeProvider();
  const save = useProviderSave();
  const stored = data?.[field] ? JSON.stringify(data[field], null, 2) : '';
  const [draft, setDraft] = useState('');
  const [invalid, setInvalid] = useState(false);
  useEffect(() => { setDraft(stored); }, [stored]);
  const commit = () => {
    if (draft.trim() === stored.trim()) { setInvalid(false); return; }
    if (draft.trim() === '') {
      setInvalid(false);
      void save.save({ [field]: null });
      return;
    }
    let parsed: unknown;
    try {
      parsed = JSON.parse(draft);
    } catch {
      setInvalid(true);
      return;
    }
    if (typeof parsed !== 'object' || parsed === null || Array.isArray(parsed)) {
      setInvalid(true);
      return;
    }
    setInvalid(false);
    void save.save({ [field]: parsed });
  };
  return <div className="w-full">
    <textarea aria-label={label} value={draft} dir="ltr" rows={3} spellCheck={false} placeholder={placeholder}
      className="w-full rounded border border-border-default bg-surface-overlay px-3 py-1.5 font-mono text-xs"
      onChange={event => { setDraft(event.target.value); setInvalid(false); }}
      onBlur={commit} />
    {invalid && <p role="alert" className="text-xs text-state-error-fg">{t('native.jsonObjectError')}</p>}
    {data?.protocol === 'anthropic_messages' && field === 'extraBody' && <p className="mt-1 text-xs text-text-tertiary">
      {t('native.requestOptionOpenAiOnly')}
    </p>}
    <SettingSaveStatus state={save.state} detail={save.detail} label={label} onRetry={save.retry} />
  </div>;
}
