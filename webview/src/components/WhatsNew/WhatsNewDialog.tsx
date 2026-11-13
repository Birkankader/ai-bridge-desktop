import { useRef } from 'react';
import { SparklesIcon } from '@heroicons/react/24/outline';
import { Dialog } from '@/components/Dialog';
import { useTranslation } from '@/i18n';
import { openGuide } from '@/utils/openGuide';
import { ReleaseNotes } from './ReleaseNotes';
import type { WhatsNewEntry } from './whatsNewStore';

const FOCUS = 'focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-border-focus';

/** The day a version was published, in the interface language; null for a date that cannot be read. */
export function publishedOn(date: string | undefined, locale: string | undefined): string | null {
  if (!date) return null;
  const time = Date.parse(date);
  if (!Number.isFinite(time)) return null;
  const options: Intl.DateTimeFormatOptions = { year: 'numeric', month: 'long', day: 'numeric' };
  try {
    return new Intl.DateTimeFormat(locale, options).format(time);
  } catch {
    return new Intl.DateTimeFormat(undefined, options).format(time);
  }
}

/**
 * What is new in the version that is running: the notes its update feed carried, with a way on to
 * the guide. Shown once by itself after an update, and again whenever the user asks.
 */
export function WhatsNewDialog({ entry, onClose }: { entry: WhatsNewEntry; onClose: () => void }) {
  const { t, i18n } = useTranslation('guide');
  const done = useRef<HTMLButtonElement>(null);
  const published = publishedOn(entry.date, i18n.language);
  const title = t('whatsNew.title', { version: entry.version });

  return (
    <Dialog label={title} onClose={onClose} initialFocus={done}
      className="flex w-full max-w-xl flex-col overflow-hidden rounded-[14px] border border-border-default bg-surface-raised shadow-lg">
      <header className="flex shrink-0 items-start gap-3 px-5 pb-3 pt-5">
        <span aria-hidden="true" className="grid h-9 w-9 shrink-0 place-items-center rounded-full bg-accent-primary-subtle text-accent-primary-hover">
          <SparklesIcon className="h-5 w-5" />
        </span>
        <div className="min-w-0 flex-1">
          <h2 className="text-base font-semibold leading-snug text-text-primary">{title}</h2>
          {published && <p className="mt-0.5 text-xs text-text-tertiary">{t('whatsNew.published', { date: published })}</p>}
        </div>
      </header>
      <div className="min-h-0 flex-1 overflow-y-auto px-5 pb-4">
        <ReleaseNotes notes={entry.notes} />
        {/* Said only where it explains something: the rest of the window is in another language. */}
        {!i18n.language?.startsWith('en') && <p className="mt-3 text-xs text-text-tertiary">{t('whatsNew.english')}</p>}
      </div>
      <footer className="flex shrink-0 flex-wrap justify-end gap-2 border-t border-border-subtle px-5 py-3">
        <button type="button" onClick={() => { onClose(); openGuide(); }}
          className={`inline-flex h-[32px] items-center rounded-[8px] px-3.5 text-sm text-text-secondary transition-colors hover:bg-surface-hover hover:text-text-primary ${FOCUS}`}>
          {t('whatsNew.openGuide')}
        </button>
        <button ref={done} type="button" onClick={onClose}
          className={`inline-flex h-[32px] items-center rounded-[8px] bg-accent-primary px-3.5 text-sm font-medium text-accent-primary-fg transition-colors hover:bg-accent-primary-hover ${FOCUS}`}>
          {t('whatsNew.close')}
        </button>
      </footer>
    </Dialog>
  );
}
