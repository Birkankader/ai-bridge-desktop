import { ChartBarIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';

/** Opens the official Claude usage report without probing a third-party kit. */
export function TokenBatteryButton({ className = '' }: { className?: string }) {
  const { t } = useTranslation('aibridge');
  return <button type="button" aria-label={t('independence.providerUsage')} title={t('independence.providerUsage')}
    onClick={() => window.dispatchEvent(new CustomEvent('open-account-usage'))}
    className={`rounded px-1.5 py-1 text-text-secondary hover:bg-surface-hover hover:text-text-primary ${className}`}>
    <ChartBarIcon className="h-4 w-4" />
  </button>;
}
