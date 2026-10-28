import { useLayoutEffect, useRef, useState, type KeyboardEvent } from 'react';
import { Portal } from '../Portal';
import { layerZIndex, topLayerDepth, useDismissableLayer } from '../Dialog';

export interface RailMenuItem {
  id: string;
  label: string;
  onSelect: () => void;
  /** Drawn in the error colour: the item removes something. */
  danger?: boolean;
}

interface Props {
  /** Where to open it, in viewport px (the pointer, or the corner of the button that asked). */
  x: number;
  y: number;
  label: string;
  items: RailMenuItem[];
  onClose: () => void;
}

const EDGE = 4;

/**
 * The small menu behind a rail row: open in a new window, rename, delete.
 *
 * Drawn in a portal so the rail's own scroll area cannot clip it, and as a
 * dismissable layer so Escape closes it before it closes anything under it.
 * The first item takes focus; arrows move, Home and End jump, Enter runs.
 */
export function RailMenu({ x, y, label, items, onClose }: Props) {
  const ref = useRef<HTMLDivElement>(null);
  const [position, setPosition] = useState<{ left: number; top: number } | null>(null);
  const zIndex = useRef(layerZIndex(topLayerDepth() + 1)).current;

  useDismissableLayer({ root: ref, onClose, modal: false });

  // Placed once its size is known, so it flips up or left instead of running
  // off the window. The page may carry CSS zoom (the UI zoom level) and the menu
  // is drawn inside it, so the viewport px are divided back.
  useLayoutEffect(() => {
    const element = ref.current;
    if (!element) return;
    const zoom = parseFloat(document.documentElement.style.zoom) || 1;
    const width = element.offsetWidth * zoom;
    const height = element.offsetHeight * zoom;
    const left = Math.max(EDGE, Math.min(x, window.innerWidth - width - EDGE));
    const top = y + height > window.innerHeight - EDGE ? Math.max(EDGE, y - height) : y;
    setPosition({ left: left / zoom, top: top / zoom });
  }, [x, y]);

  // Focus goes to the first item once the menu is placed and so visible: an
  // element that is still `visibility: hidden` refuses focus.
  useLayoutEffect(() => {
    if (position) ref.current?.querySelector<HTMLElement>('[role="menuitem"]')?.focus();
  }, [position]);

  useLayoutEffect(() => {
    const onPointerDown = (event: PointerEvent) => {
      if (!ref.current?.contains(event.target as Node)) onClose();
    };
    document.addEventListener('pointerdown', onPointerDown, true);
    window.addEventListener('blur', onClose);
    window.addEventListener('resize', onClose);
    return () => {
      document.removeEventListener('pointerdown', onPointerDown, true);
      window.removeEventListener('blur', onClose);
      window.removeEventListener('resize', onClose);
    };
  }, [onClose]);

  const move = (event: KeyboardEvent<HTMLDivElement>) => {
    const buttons = Array.from(ref.current?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? []);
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
        style={{ position: 'fixed', left: position?.left ?? x, top: position?.top ?? y, zIndex, visibility: position ? 'visible' : 'hidden' }}
        className="min-w-[11rem] p-1 bg-surface-overlay border border-border-default rounded-lg shadow-token-lg text-[1rem]"
      >
        {items.map(item => (
          <button
            key={item.id}
            type="button"
            role="menuitem"
            onClick={() => { onClose(); item.onSelect(); }}
            className={`w-full text-start px-2.5 py-1.5 rounded-md hover:bg-surface-hover focus-visible:bg-surface-hover focus:outline-none ${item.danger ? 'text-state-error-fg' : 'text-text-primary'}`}
          >
            {item.label}
          </button>
        ))}
      </div>
    </Portal>
  );
}
