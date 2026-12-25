import { useId, useRef, type ReactNode } from 'react';
import { ChevronRightIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';

const FOCUS = 'focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus';

/**
 * A page's rows for experts, folded under its other boxes: a heading that is one disclosure
 * button (a chevron, "Advanced" and how many settings it holds), and the rows only while open.
 * Closed, one dim line under it names what is inside, as far as the line goes.
 * A heading row, like a list's disclosure rows, so not a `Button`.
 */
export function SettingFold({ names, open, onToggle, children }: {
  /** The labels of the settings inside, in their order. */
  names: string[];
  open: boolean;
  onToggle: () => void;
  children: ReactNode;
}) {
  const { t } = useTranslation('settings');
  const bodyId = useId();
  const namesId = useId();
  const body = useRef<HTMLDivElement>(null);

  const toggle = () => {
    // A field being edited saves when it loses focus. Closing the box removes the field, and a
    // field that is removed never loses focus, so it is let go of first. (WebKit does not move
    // focus to a button that is clicked.)
    const active = document.activeElement;
    if (active instanceof HTMLElement && body.current?.contains(active)) active.blur();
    onToggle();
  };

  return (
    <section className="workbench-setting-fold" data-setting-fold data-open={open}>
      <h2 className="workbench-section-title">
        <button type="button" aria-expanded={open} aria-controls={bodyId} aria-describedby={open ? undefined : namesId} onClick={toggle}
          className={`flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-start transition-colors hover:bg-surface-hover ${FOCUS}`}>
          <ChevronRightIcon aria-hidden className={`h-4 w-4 shrink-0 text-text-tertiary transition-transform ${open ? 'rotate-90' : 'rtl:rotate-180'}`} />
          <span>{t('groups.advanced')}</span>{' '}
          <span className="font-normal text-text-tertiary">{t('groups.advancedCount', { count: names.length })}</span>
        </button>
      </h2>
      {!open && <p id={namesId} className="m-0 truncate pe-2 ps-8 text-label text-text-tertiary">{names.join(' · ')}</p>}
      {open && <div id={bodyId} ref={body}>{children}</div>}
    </section>
  );
}
