import { useEffect, useState } from 'react';
import { useTranslation } from '@/i18n';
import type { SettingSaveState } from './useSavedSetting';

/** How long a successful save keeps saying "Saved" before the current value alone speaks. */
const SAVED_VISIBLE_MS = 2500;

/**
 * Saving, Saved or a failure, under the control it belongs to. "Saved" is
 * transient: the row's own value already shows the result, so a permanent
 * "Saved" would be one more line repeating it.
 */
export function SettingSaveStatus({ state, label, onRetry, detail }: {
  state: SettingSaveState;
  label: string;
  onRetry: () => void;
  /** Why the save failed, in the words of whoever refused it. */
  detail?: string;
}) {
  const { t } = useTranslation('settings');
  const [savedHidden, setSavedHidden] = useState(false);

  useEffect(() => {
    if (state !== 'saved') {
      setSavedHidden(false);
      return;
    }
    const timer = setTimeout(() => setSavedHidden(true), SAVED_VISIBLE_MS);
    return () => clearTimeout(timer);
  }, [state]);

  if (state === 'idle' || (state === 'saved' && savedHidden)) return null;
  const text = t(`save.${state}`);
  return (
    <div className="mt-1 flex flex-wrap items-center gap-2 text-xs">
      <span role={state === 'error' ? 'alert' : 'status'} aria-label={`${label}: ${text}`}
        className={state === 'error' ? 'text-state-error-fg' : 'text-text-tertiary'}>
        {text}
        {state === 'error' && detail ? `: ${detail}` : ''}
      </span>
      {state === 'error' && <button type="button" onClick={onRetry}
        aria-label={t('save.retryFor', { label })}
        className="text-text-link underline underline-offset-2 focus-visible:outline focus-visible:outline-2">
        {t('save.retry')}
      </button>}
    </div>
  );
}
