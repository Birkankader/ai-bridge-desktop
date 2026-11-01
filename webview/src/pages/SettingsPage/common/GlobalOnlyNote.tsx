import { useTranslation } from '@/i18n';
import { useShowGlobalScope } from './useShowGlobalScope';

/**
 * The one sentence under a setting that exists in the global scope only (see
 * GLOBAL_ONLY_SETTING_KEYS), shown while the project tab is open: the value on
 * screen is the global one and cannot be changed from here. The button beside it
 * switches the tab to "All projects", where it can.
 */
export function GlobalOnlyNote() {
  const { t } = useTranslation('settings');
  const showGlobal = useShowGlobalScope();

  return (
    <p data-testid="global-only-note" className="m-0 mt-1 text-[0.9231rem] font-medium text-text-secondary">
      {t('scope.globalOnly')}
      {showGlobal && (
        <>
          {' '}
          <button
            type="button"
            onClick={showGlobal}
            className="inline cursor-pointer border-0 bg-transparent p-0 text-[0.9231rem] font-medium text-accent-primary-hover underline underline-offset-2 hover:text-accent-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
          >
            {t('scope.editInGlobal')}
          </button>
        </>
      )}
    </p>
  );
}
