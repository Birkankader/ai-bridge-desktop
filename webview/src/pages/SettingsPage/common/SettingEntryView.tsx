import { StreamSafeErrorBoundary } from '@/components/StreamSafeErrorBoundary';
import { ErrorNotice } from '@/components/ErrorNotice';
import { useTranslation } from '@/i18n';
import type { SettingEntry } from '../catalog';

/** A setting, on its page or among search results. One that fails to draw is shown as failed in its own place; the rest goes on working. */
export function SettingEntryView({ entry }: { entry: SettingEntry }) {
  const { t } = useTranslation('settings');
  const Component = entry.component;
  return (
    <StreamSafeErrorBoundary renderKey={entry.id} fallback={(retry, error) => (
      <ErrorNotice
        variant="inline"
        title={t('entryError.title')}
        explanation={t('entryError.explanation')}
        error={error}
        retryLabel={t('entryError.retry')}
        onRetry={retry}
      />
    )}>
      <Component />
    </StreamSafeErrorBoundary>
  );
}
