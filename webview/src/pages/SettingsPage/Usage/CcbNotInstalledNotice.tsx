import { useTranslation } from '@/i18n';

/** Kept as the local fallback for older cached usage responses. */
export function CcbNotInstalledNotice(_props: { onRetry?: () => void; isLoading?: boolean }) {
  const { t } = useTranslation('aibridge');
  return <p role="status" className="mb-4 text-sm leading-relaxed text-text-secondary">{t('independence.usageUnavailable')}</p>;
}
