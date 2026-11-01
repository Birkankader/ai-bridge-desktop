import { useEffect, useId, useRef, useState } from 'react';
import { ChevronDownIcon } from '@heroicons/react/20/solid';
import { useEffort } from '@/hooks/useEffort';
import { buildEffortLevels, EFFORT_AUTO } from '@/types/effort';
import { useTranslation } from '@/i18n';
import { Tag } from './Tag';
import { cn } from '@/utils/cn';
import { useEscapeLayer } from '@/components/escapeLayer';

/**
 * The effort level as a chip in the composer's bottom row (board 2A): it names
 * the current level and opens the list of the levels the model supports. It is
 * the same setting the mode panel's slider and the effort command change
 * (`useEffort`), so nothing is saved by a path of its own.
 *
 * Draws nothing for a model that does not support effort.
 */
export function EffortChip() {
  const { t } = useTranslation('common');
  const { supportsEffort, levels, current, def, ultracodeAvailable, ultracodeEnabled, setLevel, enableUltracode, isSaving } = useEffort();
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);
  const menuId = useId();
  // While the list is open Escape closes it, not the question waiting in the stream.
  useEscapeLayer(open);

  // Opening moves focus into the list, onto the current level, so the arrows work at once.
  useEffect(() => {
    if (!open) return;
    const items = menuRef.current?.querySelectorAll<HTMLButtonElement>('[role="menuitemradio"]');
    const current = Array.from(items ?? []).find(item => item.getAttribute('aria-checked') === 'true');
    (current ?? items?.[0])?.focus();
  }, [open]);

  const moveFocus = (event: React.KeyboardEvent<HTMLDivElement>) => {
    if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp') return;
    const items = Array.from(menuRef.current?.querySelectorAll<HTMLButtonElement>('[role="menuitemradio"]') ?? []);
    const at = items.indexOf(document.activeElement as HTMLButtonElement);
    const next = event.key === 'ArrowDown' ? (at + 1) % items.length : (at - 1 + items.length) % items.length;
    event.preventDefault();
    items[next]?.focus();
  };

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (event: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(event.target as Node)) setOpen(false);
    };
    // The open list owns Escape, regardless of listener order: close it and leave the key at that.
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return;
      event.preventDefault();
      event.stopPropagation();
      setOpen(false);
    };
    document.addEventListener('mousedown', onPointerDown);
    document.addEventListener('keydown', onKeyDown, true);
    return () => {
      document.removeEventListener('mousedown', onPointerDown);
      document.removeEventListener('keydown', onKeyDown, true);
    };
  }, [open]);

  if (!supportsEffort) return null;

  const label = ultracodeEnabled ? t('effortLevels.ultracode') : def.label;
  const selected = ultracodeEnabled ? 'ultracode' : current;
  const items = [
    { key: EFFORT_AUTO, label: t('effortLevels.auto'), apply: () => setLevel(EFFORT_AUTO) },
    ...buildEffortLevels(levels).map(level => ({ key: level.key, label: level.label, apply: () => setLevel(level.key) })),
    ...(ultracodeAvailable ? [{ key: 'ultracode', label: t('effortLevels.ultracode'), apply: enableUltracode }] : []),
  ];

  return (
    <div ref={rootRef} className="relative shrink-0">
      <Tag
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={open ? menuId : undefined}
        aria-label={t('effortControl.chipLabel', { level: label })}
        title={t('effortControl.label')}
        disabled={isSaving}
        onClick={() => setOpen(value => !value)}
      >
        <span className="truncate">{t('effortControl.chipLabel', { level: label })}</span>
        <ChevronDownIcon className="h-[14px] w-[14px] shrink-0 text-text-tertiary" aria-hidden="true" />
      </Tag>
      {open && (
        <div
          id={menuId}
          ref={menuRef}
          onKeyDown={moveFocus}
          role="menu"
          aria-label={t('effortControl.label')}
          className="absolute bottom-full start-0 z-30 mb-[8px] min-w-[10rem] rounded-lg border border-border-default bg-surface-overlay py-[4px] shadow-token-lg"
        >
          {items.map(item => (
            <button
              key={item.key}
              type="button"
              role="menuitemradio"
              aria-checked={item.key === selected}
              onClick={() => { item.apply(); setOpen(false); }}
              className={cn(
                'flex w-full items-center justify-between gap-[12px] px-[12px] py-[6px] text-start text-[1rem] text-text-primary hover:bg-surface-hover focus-visible:bg-surface-hover focus-visible:outline-none',
                item.key === selected && 'font-semibold',
              )}
            >
              <span>{item.label}</span>
              {item.key === selected && <span aria-hidden="true" className="text-accent-primary">{'\u2713'}</span>}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
