import { useCallback, useEffect, useRef, useState } from 'react';
import { EllipsisVerticalIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';
import { RuntimeResourcesButton } from '@/components/RuntimeResources';
import { DockEditor } from './DockEditor';

/**
 * The ⋮ button and its popover: every header item in one list, each row runs
 * its item and has an eye that also puts it in the dock beside ⋮ (DockEditor).
 *
 * The popover is a non-modal dialog, not an ARIA menu: next to the rows that
 * run something it holds drag handles and eye toggles, and a menu may only
 * contain menu items. The arrow keys still move between the rows that run
 * (`data-dock-run`), Tab walks every control, and Esc, a click outside or focus
 * leaving the popover closes it.
 *
 * It also mounts the resources drawer once; the row and the docked icon both
 * open it through the same window event.
 */
export function OverflowMenu() {
  const { t } = useTranslation('chat');
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const title = t('sessionHeader.dock.overflowTitle');

  const closeToTrigger = useCallback(() => {
    setOpen(false);
    trigger.current?.focus();
  }, []);

  useEffect(() => {
    if (!open) return;
    ref.current?.querySelector<HTMLButtonElement>('[data-dock-run]')?.focus();
    const dismiss = (event: MouseEvent) => {
      if (!ref.current?.contains(event.target as Node)) setOpen(false);
    };
    document.addEventListener('mousedown', dismiss);
    return () => document.removeEventListener('mousedown', dismiss);
  }, [open]);

  return <>
    <div className="relative flex-shrink-0" ref={ref}
      onBlur={event => {
        if (open && !ref.current?.contains(event.relatedTarget as Node | null)) setOpen(false);
      }}
      onKeyDown={event => {
        if (!open || event.defaultPrevented) return;
        if (event.key === 'Escape') {
          event.preventDefault(); event.stopPropagation(); closeToTrigger();
        } else if (['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) {
          // On a drag handle the arrows belong to a keyboard reorder.
          if ((event.target as HTMLElement).closest('[data-dock-handle]')) return;
          event.preventDefault();
          const rows = Array.from(ref.current?.querySelectorAll<HTMLButtonElement>('[data-dock-run]') ?? []);
          // The row holding focus, whether focus is on its run button or its eye.
          const current = rows.findIndex(row => row.closest('[data-dock-item]')?.contains(document.activeElement));
          const step = event.key === 'ArrowDown' ? 1 : -1;
          const next = event.key === 'Home' ? 0
            : event.key === 'End' ? rows.length - 1
              : current < 0 ? (step > 0 ? 0 : rows.length - 1)
                : (current + step + rows.length) % rows.length;
          rows[next]?.focus();
        }
      }}>
      <button ref={trigger} type="button" onClick={() => setOpen(value => !value)}
        className="p-1 rounded text-text-secondary hover:text-text-primary hover:bg-surface-hover"
        title={title} aria-label={title} aria-haspopup="dialog" aria-expanded={open}>
        <EllipsisVerticalIcon className="w-5 h-5" />
      </button>
      {/* tabIndex -1 lets a click on the popover's padding keep focus inside it,
          so that click does not read as focus leaving and close it. */}
      {open && <div role="dialog" aria-label={title} tabIndex={-1}
        className="absolute end-0 top-full mt-2 w-64 max-w-[calc(100vw-24px)] p-1 bg-surface-raised border border-border-default rounded-md shadow-xl z-50 focus:outline-none">
        <DockEditor onRun={closeToTrigger} />
      </div>}
    </div>
    <RuntimeResourcesButton hiddenTrigger />
  </>;
}
