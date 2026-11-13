import { lazy, Suspense, useState, type ComponentType } from 'react';
import { useTranslation } from '@/i18n';
import { StreamSafeErrorBoundary } from './StreamSafeErrorBoundary';
import { ErrorNotice } from './ErrorNotice';

/** Load an optional view when opened; a failed chunk never replaces the chat. */
export function createDeferredView<Props extends object>(load: () => Promise<{ default: ComponentType<Props> }>) {
  // React.lazy remembers a rejected promise. Retry needs a fresh lazy instance,
  // otherwise resetting only the error boundary just throws the same rejection.
  const createView = () => lazy(async () => {
    const { default: LoadedView } = await load();
    // The wrapper has a concrete prop shape; React.lazy's ref-aware types
    // cannot otherwise infer a generic component's passthrough props.
    return { default: ({ viewProps }: { viewProps: Props }) => <LoadedView {...viewProps} /> };
  });

  return function DeferredView(props: Props) {
    const { t } = useTranslation('common');
    const [attempt, setAttempt] = useState(0);
    const [View, setView] = useState(createView);
    const retry = () => {
      setAttempt(value => value + 1);
      setView(() => createView());
    };

    return (
      <StreamSafeErrorBoundary renderKey={attempt} fallback={(_reset, error) => (
        <ErrorNotice
          variant="page"
          title={t('errorBoundary.pageFailed')}
          explanation={t('errorBoundary.pageExplanation')}
          error={error}
          retryLabel={t('errorBoundary.retry')}
          onRetry={retry}
        />
      )}>
        <Suspense fallback={
          <div role="status" aria-busy="true" className="flex min-h-24 items-center justify-center p-6 text-sm text-text-secondary">
            {t('loading')}
          </div>
        }>
          <View viewProps={props} />
        </Suspense>
      </StreamSafeErrorBoundary>
    );
  };
}
