import { useCallback, useRef, type ReactNode } from 'react';
import { XMarkIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';
import { clampPanelHeight, PANEL_DEFAULT_PX, persistPanelHeight, type BottomPanelId } from './panelState';
import './panels.css';

/**
 * The frame of a bottom panel: a resize grip along its top edge, a title row, and
 * the panel's own content. The grip drags upward to grow the panel; the height is
 * kept per window (see panelState).
 */
export function PanelChrome({
  id,
  title,
  height,
  onHeight,
  onClose,
  children,
  footer,
}: {
  id: BottomPanelId;
  title: string;
  height: number;
  onHeight: (height: number) => void;
  onClose: () => void;
  children: ReactNode;
  footer?: ReactNode;
}) {
  const { t } = useTranslation('chat');
  const drag = useRef<{ startY: number; startHeight: number } | null>(null);

  const onPointerDown = useCallback(
    (event: React.PointerEvent<HTMLDivElement>) => {
      if (event.button !== 0) return;
      event.currentTarget.setPointerCapture(event.pointerId);
      drag.current = { startY: event.clientY, startHeight: height };
    },
    [height],
  );

  const onPointerMove = useCallback(
    (event: React.PointerEvent<HTMLDivElement>) => {
      const current = drag.current;
      if (!current) return;
      onHeight(clampPanelHeight(current.startHeight - (event.clientY - current.startY)));
    },
    [onHeight],
  );

  const onPointerUp = useCallback(() => {
    if (!drag.current) return;
    drag.current = null;
    persistPanelHeight(id, height);
  }, [height, id]);

  return (
    <section
      data-bottom-panel={id}
      aria-label={title}
      className="relative flex shrink-0 flex-col border-t border-border-default bg-surface-base"
      style={{ height }}
    >
      <div
        role="separator"
        aria-orientation="horizontal"
        aria-label={t('panels.resize')}
        tabIndex={0}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        onKeyDown={(event) => {
          if (event.key !== 'ArrowUp' && event.key !== 'ArrowDown') return;
          event.preventDefault();
          const next = clampPanelHeight(height + (event.key === 'ArrowUp' ? 16 : -16));
          onHeight(next);
          persistPanelHeight(id, next);
        }}
        onDoubleClick={() => {
          const next = clampPanelHeight(PANEL_DEFAULT_PX);
          onHeight(next);
          persistPanelHeight(id, next);
        }}
        className="absolute -top-1 inset-x-0 z-10 h-2 cursor-row-resize touch-none focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
      />
      <header className="flex shrink-0 items-center gap-2 border-b border-border-subtle px-3 py-1">
        <span className="text-[0.8461rem] font-semibold text-text-secondary">{title}</span>
        <div className="min-w-0 flex-1">{footer}</div>
        <button
          type="button"
          onClick={onClose}
          title={t('panels.close')}
          aria-label={t('panels.close')}
          className="rounded p-1 text-text-tertiary hover:bg-surface-hover hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
        >
          <XMarkIcon className="h-4 w-4" />
        </button>
      </header>
      <div className="flex min-h-0 flex-1">{children}</div>
    </section>
  );
}
