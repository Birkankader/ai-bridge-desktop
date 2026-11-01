import { useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode, type RefObject } from 'react';
import { Portal } from '../Portal';
import { layerZIndex, topLayerDepth, useDismissableLayer } from '../Dialog';

export interface RailMenuItem {
  id: string;
  label: string;
  onSelect: () => void;
  /** Drawn in the error colour: the item removes something. */
  danger?: boolean;
  /** A 16px mark before the label. Decoration: the label names the item. */
  icon?: ReactNode;
  /** The quiet word at the far side: a time, a count. */
  meta?: string;
  /** A real `disabled` button: dimmed, and the arrow keys skip it. */
  disabled?: boolean;
  /** Tooltip: what a disabled item would need before it can work. */
  title?: string;
}

/** A line between two groups of items. */
export interface RailMenuSeparator {
  id: string;
  separator: true;
}

export type RailMenuEntry = RailMenuItem | RailMenuSeparator;

interface Props {
  /**
   * Where to open it, in viewport px: the pointer, or the corner of the button
   * that asked. With `placement="above"` [y] is the top of that button.
   */
  x: number;
  y: number;
  label: string;
  items: RailMenuEntry[];
  onClose: () => void;
  /**
   * `below` (the default) hangs the menu from [y] and flips it up when there is
   * no room. `above` ends it at [y], for a button at the foot of the rail.
   */
  placement?: 'below' | 'above';
  /** The menu is at least this wide, in viewport px (the width of the button that opened it). */
  minWidth?: number;
  /**
   * The button that opened the menu. Focus goes back to it when the menu closes,
   * and a press on it is not an outside click, so the button's own click can
   * close a menu it opened instead of closing it and opening it again.
   */
  trigger?: RefObject<HTMLElement>;
}

const EDGE = 4;

/** The page's CSS zoom (the UI zoom level); the menu is drawn inside it. */
function pageZoom(): number {
  return parseFloat(document.documentElement.style.zoom) || 1;
}

/**
 * The small menu behind a rail row or button: open in a new window, rename,
 * delete; or the user menu at the foot of the rail.
 *
 * Drawn in a portal so the rail's own scroll area cannot clip it, and as a
 * dismissable layer so Escape closes it before it closes anything under it.
 * The first enabled item takes focus; arrows move (skipping disabled items),
 * Home and End jump, Enter runs.
 */
export function RailMenu({ x, y, label, items, onClose, placement = 'below', minWidth, trigger }: Props) {
  const ref = useRef<HTMLDivElement>(null);
  const [position, setPosition] = useState<{ left: number; top: number } | null>(null);
  const zIndex = useRef(layerZIndex(topLayerDepth() + 1)).current;

  useDismissableLayer({ root: ref, onClose, modal: false, trigger });

  // Placed once its size is known, so it flips up or left instead of running
  // off the window. The page may carry CSS zoom (the UI zoom level) and the menu
  // is drawn inside it, so the viewport px are divided back.
  useLayoutEffect(() => {
    const element = ref.current;
    if (!element) return;
    const zoom = pageZoom();
    const width = element.offsetWidth * zoom;
    const height = element.offsetHeight * zoom;
    const left = Math.max(EDGE, Math.min(x, window.innerWidth - width - EDGE));
    const flipUp = placement === 'above' || y + height > window.innerHeight - EDGE;
    const top = flipUp ? Math.max(EDGE, y - height) : y;
    setPosition({ left: left / zoom, top: top / zoom });
  }, [x, y, placement]);

  // Focus goes to the first enabled item once the menu is placed and so visible:
  // an element that is still `visibility: hidden` refuses focus.
  useLayoutEffect(() => {
    if (position) ref.current?.querySelector<HTMLElement>('[role="menuitem"]:not(:disabled)')?.focus();
  }, [position]);

  useLayoutEffect(() => {
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target as Node;
      if (ref.current?.contains(target) || trigger?.current?.contains(target)) return;
      onClose();
    };
    document.addEventListener('pointerdown', onPointerDown, true);
    window.addEventListener('blur', onClose);
    window.addEventListener('resize', onClose);
    return () => {
      document.removeEventListener('pointerdown', onPointerDown, true);
      window.removeEventListener('blur', onClose);
      window.removeEventListener('resize', onClose);
    };
  }, [onClose, trigger]);

  const move = (event: KeyboardEvent<HTMLDivElement>) => {
    const buttons = Array.from(ref.current?.querySelectorAll<HTMLElement>('[role="menuitem"]:not(:disabled)') ?? []);
    if (!buttons.length) return;
    const at = buttons.indexOf(document.activeElement as HTMLElement);
    let next: number | null = null;
    if (event.key === 'ArrowDown') next = (at + 1) % buttons.length;
    else if (event.key === 'ArrowUp') next = (at - 1 + buttons.length) % buttons.length;
    else if (event.key === 'Home') next = 0;
    else if (event.key === 'End') next = buttons.length - 1;
    else if (event.key === 'Tab') {
      event.preventDefault();
      onClose();
      return;
    }
    if (next === null) return;
    event.preventDefault();
    buttons[next].focus();
  };

  return (
    <Portal>
      <div
        ref={ref}
        role="menu"
        aria-label={label}
        onKeyDown={move}
        style={{
          position: 'fixed',
          left: position?.left ?? x,
          top: position?.top ?? y,
          zIndex,
          visibility: position ? 'visible' : 'hidden',
          minWidth: minWidth === undefined ? undefined : minWidth / pageZoom(),
        }}
        className="min-w-[11rem] p-1 bg-surface-overlay border border-border-default rounded-lg shadow-token-lg text-[1rem]"
      >
        {items.map(item => 'separator' in item ? (
          <div key={item.id} role="separator" className="my-1 border-t border-border-default" />
        ) : (
          <button
            key={item.id}
            type="button"
            role="menuitem"
            disabled={item.disabled}
            title={item.title}
            onClick={() => { onClose(); item.onSelect(); }}
            className={`flex w-full items-center gap-2.5 text-start px-2.5 py-1.5 rounded-md hover:bg-surface-hover focus-visible:bg-surface-hover focus:outline-none disabled:cursor-not-allowed disabled:opacity-50 disabled:hover:bg-transparent ${item.danger ? 'text-state-error-fg' : 'text-text-primary'}`}
          >
            {item.icon && <span aria-hidden="true" className="grid shrink-0 text-text-secondary">{item.icon}</span>}
            <span className="min-w-0 flex-1">{item.label}</span>
            {item.meta && <span className="shrink-0 ps-3 text-[0.923rem] text-text-secondary">{item.meta}</span>}
          </button>
        ))}
      </div>
    </Portal>
  );
}
