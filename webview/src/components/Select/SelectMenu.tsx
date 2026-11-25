import { useEffect, useLayoutEffect, useState, type RefObject } from 'react';
import { Portal } from '../Portal';
import type { SelectOption } from './types';

/** The id of an option of one list: `${listId}-option-${index}`, named by the focused element's aria-activedescendant. */
export function optionId(listId: string, index: number): string {
  return `${listId}-option-${index}`;
}

interface Position {
  left: number;
  top: number;
  minWidth: number;
}

interface Props {
  /** The listbox's id; each option's id is built from it. */
  listId: string;
  options: SelectOption[];
  value: string;
  /** Index of the keyboard-highlighted option (-1 = none). */
  activeIndex: number;
  anchorRef: RefObject<HTMLElement>;
  menuRef: RefObject<HTMLDivElement>;
  /** Stacking order from the layer the list opens in (see layerZIndex). */
  zIndex: number;
  onSelect: (value: string) => void;
  /** Sync the active index to the option under the pointer (hover). */
  onActivate: (index: number) => void;
  /** Current filter text. Absent when this list is not searchable. */
  query?: string;
  onQueryChange?: (query: string) => void;
  searchPlaceholder?: string;
  /** Shown when the filter matches nothing. */
  emptyLabel?: string;
  /**
   * Keys pressed in the filter box. Focus sits there while searching, so the
   * list navigation keys have to be routed back to the owner rather than left
   * on the trigger, which no longer has focus.
   */
  onSearchKeyDown?: (e: React.KeyboardEvent<HTMLInputElement>) => void;
}

/**
 * Floating option list for {@link Select}.
 *
 * Rendered through {@link Portal} into `document.body` with `position: fixed`,
 * anchored to the trigger via `getBoundingClientRect`. Unlike a native
 * `<select>` popup — which the OS draws as a separate window and which JCEF
 * windowed (non-OSR) mode mis-positions (issue #96) — this list is plain DOM
 * inside the web view, so its coordinates always track the trigger.
 *
 * The only inline styles are the runtime-computed `left`/`top`/`minWidth` and
 * the `zIndex` of the layer it opens in, which cannot be expressed as build-time
 * Tailwind classes. All visual styling stays in className.
 */
export function SelectMenu(props: Props) {
  const {
    listId,
    options,
    value,
    activeIndex,
    anchorRef,
    menuRef,
    zIndex,
    onSelect,
    onActivate,
    query,
    onQueryChange,
    searchPlaceholder,
    emptyLabel,
    onSearchKeyDown,
  } = props;
  const [pos, setPos] = useState<Position | null>(null);

  useLayoutEffect(() => {
    const anchor = anchorRef.current;
    if (!anchor) return;

    const rect = anchor.getBoundingClientRect();
    const gap = 4;
    const viewportPadding = 8;
    const menu = menuRef.current;
    // On mobile <html> carries CSS `zoom` (x1.25). getBoundingClientRect() and
    // window.innerHeight report visual px (zoom already applied), but this menu
    // is painted through a Portal into <body>, still inside that zoom context —
    // so a raw fixed `top` would be multiplied by zoom AGAIN and the menu would
    // drift down (issue: detached below the trigger). Compute the placement in
    // visual px (promoting the unzoomed offsetWidth/Height by zoom), then divide
    // the final fixed offsets by zoom to cancel the context scaling. zoom is 1
    // on desktop, making this a no-op there.
    const zoom = parseFloat(document.documentElement.style.zoom) || 1;
    const menuHeight = (menu?.offsetHeight ?? 0) * zoom;
    // Right-align the menu to the trigger: when the list is wider than the
    // trigger it grows leftward, keeping its right edge flush with the trigger.
    const menuWidth = Math.max((menu?.offsetWidth ?? 0) * zoom, rect.width);
    const spaceBelow = window.innerHeight - rect.bottom;
    const openUp = spaceBelow < menuHeight + gap && rect.top > spaceBelow;

    const leftVisual = Math.max(viewportPadding, rect.right - menuWidth);
    const topVisual = openUp ? rect.top - menuHeight - gap : rect.bottom + gap;
    setPos({
      left: leftVisual / zoom,
      top: topVisual / zoom,
      minWidth: rect.width / zoom,
    });
  }, [anchorRef, menuRef, options]);

  // Keep the keyboard-highlighted option in view as Arrow keys move it.
  useEffect(() => {
    if (activeIndex < 0) return;
    const el = document.getElementById(optionId(listId, activeIndex));
    // scrollIntoView is unimplemented in jsdom; guard so tests don't throw.
    el?.scrollIntoView?.({ block: 'nearest' });
  }, [activeIndex, listId]);

  return (
    <Portal>
      <div
        ref={menuRef}
        id={listId}
        role="listbox"
        className="fixed max-h-72 overflow-y-auto rounded-xl border border-border-default bg-surface-raised p-1 shadow-token-lg"
        style={{ left: pos?.left ?? 0, top: pos?.top ?? 0, minWidth: pos?.minWidth ?? 0, zIndex }}
      >
        {onQueryChange && (
          // Sticky so it survives scrolling a long list, and stopPropagation on
          // keys so typing here never reaches the trigger's Arrow/Enter handling
          // — otherwise a space in the query would commit an option.
          <div className="sticky top-0 z-10 bg-surface-raised px-1 pb-1 pt-0.5">
            <input
              type="text"
              autoFocus
              value={query ?? ''}
              placeholder={searchPlaceholder}
              role="combobox"
              aria-expanded
              aria-controls={listId}
              aria-autocomplete="list"
              aria-activedescendant={activeIndex >= 0 ? optionId(listId, activeIndex) : undefined}
              onChange={(e) => onQueryChange(e.target.value)}
              onKeyDown={onSearchKeyDown}
              className="w-full rounded-lg border border-border-control bg-surface-base px-2.5 py-1.5 text-sm text-text-primary placeholder-text-tertiary"
            />
          </div>
        )}

        {options.length === 0 && (
          <p className="px-3 py-2 text-sm text-text-tertiary">{emptyLabel}</p>
        )}

        {options.map((option, index) => {
          const isSelected = option.value === value;
          const isActive = index === activeIndex;
          return (
            <button
              key={option.value}
              id={optionId(listId, index)}
              type="button"
              role="option"
              value={option.value}
              aria-selected={isSelected}
              title={option.title}
              onClick={() => onSelect(option.value)}
              onMouseEnter={() => onActivate(index)}
              className={`flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-start text-sm transition-colors ${
                isActive ? 'bg-surface-hover' : ''
              } ${isSelected ? 'text-text-primary' : 'text-text-secondary'} ${
                option.italic ? 'italic text-text-tertiary' : ''
              }`}
            >
              <span className="truncate">{option.label}</span>
              {isSelected && (
                <span aria-hidden className="flex-shrink-0 text-accent-primary">
                  ✓
                </span>
              )}
            </button>
          );
        })}
      </div>
    </Portal>
  );
}
