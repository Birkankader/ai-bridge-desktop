import { useTranslation } from '@/i18n';
import { toggleSummary, useSummaryOffered, useSummaryPlace } from './summaryState';

/**
 * Shows and hides the summary beside the chat, from the top bar. It is there in a Git project; the
 * icon is coloured while the summary is on screen, as the panels' own button beside it is.
 */
export function SummaryButton() {
  const { t } = useTranslation('chat');
  const offered = useSummaryOffered();
  const shown = useSummaryPlace() !== null;
  if (!offered) return null;
  const label = t('summary.toggle');
  return (
    <button
      type="button"
      onClick={toggleSummary}
      aria-pressed={shown}
      data-summary-button
      className={`p-1 rounded transition-colors hover:bg-surface-hover ${shown ? 'text-text-link' : 'text-text-secondary hover:text-text-primary'}`}
      title={label}
      aria-label={label}
    >
      <svg aria-hidden="true" width="20" height="20" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round">
        <rect x="2.75" y="3.75" width="14.5" height="12.5" rx="2" />
        <path d="M11 7.25h3.5M11 10h3.5M11 12.75h2" />
      </svg>
    </button>
  );
}
