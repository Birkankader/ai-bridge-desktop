import { useTranslation } from '@/i18n';
import type { SettingSaveState } from './useSavedSetting';

export function SettingSaveStatus({ state, label, onRetry }: {
  state: SettingSaveState;
  label: string;
  onRetry: () => void;
}) {
  const { t } = useTranslation('settings');
  if (state === 'idle') return null;
  const text = t(`save.${state}`);
  return (
    <div className="mt-1 flex flex-wrap items-center gap-2 text-xs">
      <span role={state === 'error' ? 'alert' : 'status'} aria-label={`${label}: ${text}`}
        className={state === 'error' ? 'text-state-error-fg' : 'text-text-tertiary'}>
        {text}
      </span>
      {state === 'error' && <button type="button" onClick={onRetry}
        aria-label={t('save.retryFor', { label })}
        className="text-text-link underline underline-offset-2 focus-visible:outline focus-visible:outline-2">
        {t('save.retry')}
      </button>}
    </div>
  );
}
