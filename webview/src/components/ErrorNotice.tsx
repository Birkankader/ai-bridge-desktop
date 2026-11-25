import { useState } from 'react';
import { ExclamationTriangleIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';
import { cn } from '@/utils/cn';
import { Button } from '@/components/Button';

/**
 * What a part of the app shows when it failed to draw: what happened, what the
 * user can do, the error's own words to copy into a report, and a way to try
 * again. `page` fills and centres in the space the part had (a window, a page);
 * `inline` stays the size of the row it replaces, so the rows around it work on.
 */
export function ErrorNotice({ variant, title, explanation, error, retryLabel, onRetry }: {
  variant: 'page' | 'inline';
  title: string;
  explanation?: string;
  error?: Error | string | null;
  retryLabel: string;
  onRetry: () => void;
}) {
  const { t } = useTranslation('common');
  const [copied, setCopied] = useState(false);
  const message = error instanceof Error ? error.message : error ?? '';
  const details = error instanceof Error && error.stack ? error.stack : message;

  const copy = () => {
    void navigator.clipboard?.writeText(`${title}\n${details}`).then(
      () => setCopied(true),
      () => setCopied(false),
    );
  };

  const page = variant === 'page';
  return (
    <div
      role="alert"
      className={cn(
        page
          ? 'flex h-full min-h-48 w-full items-center justify-center p-6'
          : 'my-1 rounded-lg border border-state-error-border bg-state-error-bg px-3 py-2.5',
      )}
    >
      <div className={cn('flex min-w-0 gap-3', page ? 'max-w-[440px] flex-col items-center text-center' : 'items-start')}>
        <ExclamationTriangleIcon
          aria-hidden="true"
          className={cn('shrink-0 text-state-error-fg', page ? 'h-8 w-8' : 'mt-0.5 h-4 w-4')}
        />
        <div className={cn('flex min-w-0 flex-col gap-1', page && 'items-center')}>
          <p className={cn('m-0 font-semibold text-text-primary', page ? 'text-heading' : 'text-body')}>{title}</p>
          {explanation && <p className="m-0 text-label text-text-secondary">{explanation}</p>}
          {message && (
            <code dir="ltr" className="mt-1 block max-w-full select-text break-words rounded bg-surface-sunken px-2 py-1 text-start font-mono text-caption text-text-secondary">
              {message}
            </code>
          )}
          <div className={cn('mt-2 flex flex-wrap gap-2', page && 'justify-center')}>
            <Button variant="primary"
              onClick={onRetry}
            >
              {retryLabel}
            </Button>
            {details && (
              <Button variant="line"
                onClick={copy}
              >
                {copied ? t('errorBoundary.copied') : t('errorBoundary.copyDetails')}
              </Button>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
