import { useId, useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode, type RefObject } from 'react';
import { CheckIcon } from '@heroicons/react/24/outline';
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
  /** The command line the item runs, at the far side in the code font; a long one is cut. */
  code?: string;
  /** Other words people use for it, English and Turkish: the command palette finds the item by them. */
  keywords?: string;
  /** A real `disabled` button: dimmed, and the arrow keys skip it. */
  disabled?: boolean;
  /** Tooltip: what a disabled item would need before it can work. */
  title?: string;
  /**
   * The item switches something on and off (a panel): a `menuitemcheckbox`, with a check mark
   * while it is on. Left out, the item is a plain action.
   */
  checked?: boolean;
}

/** A line between two groups of items. */
export interface RailMenuSeparator {
  id: string;
  separator: true;
}

/**
 * A quiet heading over a group of items: text only, never an item (arrows skip it). A screen reader
 * says it as the name of the group its items stand in.
 */
export interface RailMenuCaption {
  id: string;
  caption: string;
}

export type RailMenuEntry = RailMenuItem | RailMenuSeparator | RailMenuCaption;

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
  /**
   * `start` (the default): [x] is where the menu's left edge goes. `end`: [x] is where its right
   * edge goes, for a button at the end of a row, so the menu hangs back over the row.
   */
  align?: 'start' | 'end';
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
 * delete; the user menu at the foot of the rail; and the ⋮ menu of the top bar.
 *
 * Drawn in a portal so the rail's own scroll area cannot clip it, and as a
 * dismissable layer so Escape closes it before it closes anything under it.
 * The first enabled item takes focus; arrows move (skipping disabled items),
 * Home and End jump, Enter runs.
 */
const ITEM = '[role="menuitem"]:not(:disabled), [role="menuitemcheckbox"]:not(:disabled)';

interface Section {
  caption?: RailMenuCaption;
  entries: (RailMenuItem | RailMenuSeparator)[];
}

/** The items under a caption, up to the next line or caption, are its group. */
function sectionsOf(items: RailMenuEntry[]): Section[] {
  const sections: Section[] = [{ entries: [] }];
  for (const item of items) {
    if ('caption' in item) {
      sections.push({ caption: item, entries: [] });
      continue;
    }
    if ('separator' in item) sections.push({ entries: [] });
    sections[sections.length - 1].entries.push(item);
  }
  return sections;
}

export function RailMenu({ x, y, label, items, onClose, placement = 'below', align = 'start', minWidth, trigger }: Props) {
  const ref = useRef<HTMLDivElement>(null);
  const id = useId();
  const [position, setPosition] = useState<{ left: number; top: number; maxHeight: number } | null>(null);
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
    const start = align === 'end' ? x - width : x;
    const left = Math.max(EDGE, Math.min(start, window.innerWidth - width - EDGE));
    const below = window.innerHeight - EDGE - y;
    const above = y - EDGE;
    // With room on neither side (the ⋮ menu with the panels in it, in a low window) the menu of a
    // button keeps to the roomier side and scrolls there. Laid over its button, the second press
    // that should close it would choose an item.
    const cramped = placement === 'below' && !!trigger && height > below && height > above;
    const flipUp = placement === 'above' || (cramped ? above > below : height > below);
    const top = flipUp ? Math.max(EDGE, y - height) : y;
    const maxHeight = cramped ? Math.max(above, below) : window.innerHeight - 2 * EDGE;
    setPosition({ left: left / zoom, top: top / zoom, maxHeight: maxHeight / zoom });
  }, [x, y, placement, align, trigger]);

  // Focus goes to the first enabled item once the menu is placed, which is before its first paint.
  // It is not hidden until then: with reduced motion every property, `visibility` too, changes in a
  // transition, and an element that is still hidden refuses focus.
  useLayoutEffect(() => {
    if (position) ref.current?.querySelector<HTMLElement>(ITEM)?.focus();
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
    const buttons = Array.from(ref.current?.querySelectorAll<HTMLElement>(ITEM) ?? []);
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

  const draw = (item: RailMenuItem | RailMenuSeparator) => 'separator' in item ? (
    <div key={item.id} role="separator" className="my-1.5 border-t border-border-subtle" />
  ) : (
    <button
      key={item.id}
      type="button"
      role={item.checked === undefined ? 'menuitem' : 'menuitemcheckbox'}
      aria-checked={item.checked}
      disabled={item.disabled}
      title={item.title}
      onClick={() => { onClose(); item.onSelect(); }}
      className={`flex w-full items-center gap-2.5 text-start px-2.5 py-2 rounded-[8px] hover:bg-surface-hover focus-visible:bg-surface-hover focus:outline-none disabled:cursor-not-allowed disabled:opacity-50 disabled:hover:bg-transparent ${item.danger ? 'text-state-error-fg' : 'text-text-primary'}`}
    >
      {item.icon && <span aria-hidden="true" className={`grid shrink-0 ${item.checked ? 'text-text-link' : 'text-text-secondary'}`}>{item.icon}</span>}
      <span className="min-w-0 flex-1">{item.label}</span>
      {item.code && <code dir="ltr" title={item.code} className="max-w-[16rem] shrink-0 truncate ps-3 text-caption text-text-tertiary">{item.code}</code>}
      {item.meta && <span className="shrink-0 ps-3 text-label text-text-secondary">{item.meta}</span>}
      {/* The space is kept on every switch, so the labels do not move when one turns on. */}
      {item.checked !== undefined && (
        <CheckIcon aria-hidden="true" className={`h-4 w-4 shrink-0 text-text-link ${item.checked ? '' : 'invisible'}`} />
      )}
    </button>
  );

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
          minWidth: minWidth === undefined ? undefined : minWidth / pageZoom(),
          // A long menu (the panels in the ⋮ menu) scrolls in a low or zoomed window.
          maxHeight: position?.maxHeight ?? (window.innerHeight - 2 * EDGE) / pageZoom(),
        }}
        className="min-w-[12rem] overflow-y-auto p-1.5 bg-surface-overlay border border-border-default rounded-[12px] shadow-token-lg text-title"
      >
        {sectionsOf(items).map(({ caption, entries }) => caption ? (
          <div key={caption.id} role="group" aria-labelledby={`${id}-${caption.id}`}>
            <div id={`${id}-${caption.id}`} role="presentation" className="max-w-[20rem] px-2.5 py-1 text-label text-text-tertiary">{caption.caption}</div>
            {entries.map(draw)}
          </div>
        ) : entries.map(draw))}
      </div>
    </Portal>
  );
}
