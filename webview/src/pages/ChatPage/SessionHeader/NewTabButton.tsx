import { useSessionContext } from '@/contexts/SessionContext';
import { useTranslation } from '@/i18n';

export function NewTabButton() {
  const { t } = useTranslation('chat');
  const { openNewTab } = useSessionContext();

  return (
    <button
      id="new-tab-button"
      type="button"
      onClick={openNewTab}
      className="p-1 rounded shrink-0 transition-colors text-text-secondary hover:text-text-primary hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2"
      title={t('sessionHeader.newTab.title')}
      aria-label={t('sessionHeader.newTab.title')}
    >
      <svg aria-hidden="true" className="w-5 h-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
        <path d="M12 5v14M5 12h14" />
      </svg>
    </button>
  );
}
