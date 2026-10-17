import React, { useState } from 'react';
import { PhotoIcon } from '@heroicons/react/20/solid';
import { useTranslation } from '@/i18n';
import type { ImageSummary } from '../utils/parseUserContent';

interface ImageSummariesProps {
  summaries: ImageSummary[];
}

/**
 * Images that went to a model that cannot see images, as the text the backend
 * wrote for them (backend image-summary.ts). One chip per image; a click shows
 * exactly what the model got.
 */
export const ImageSummaries: React.FC<ImageSummariesProps> = ({ summaries }) => {
  const [open, setOpen] = useState<number | null>(null);
  const { t } = useTranslation('chatTools');

  return (
    <div className="space-y-2">
      <div className="flex flex-wrap gap-2">
        {summaries.map((summary, index) => (
          <button
            key={`image-summary-${index}`}
            type="button"
            title={t('imageSummary.title')}
            aria-expanded={open === index}
            onClick={() => setOpen(open === index ? null : index)}
            className="flex items-center gap-1.5 rounded-md border border-border-default bg-surface-hover hover:bg-surface-hover/80 px-2 py-1 text-xs text-text-secondary transition-colors"
          >
            <PhotoIcon className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
            <span className="truncate max-w-[240px]">{t('imageSummary.label', { file: summary.file })}</span>
          </button>
        ))}
      </div>
      {open !== null && summaries[open] && (
        <pre className="max-h-80 overflow-auto rounded-md border border-border-default bg-surface-overlay p-2 text-xs text-text-secondary whitespace-pre-wrap break-words">
          {summaries[open].text}
        </pre>
      )}
    </div>
  );
};
