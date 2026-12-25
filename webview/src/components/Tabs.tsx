import { useEffect, useRef, type CSSProperties, type KeyboardEvent, type ReactNode } from 'react';

/**
 * A row of tabs: a choice between views of one place. One look a kind of place, drawn by
 * `.app-tabs` in `styles/atmosphere.css`:
 *
 * - `segmented`: a sunken track with the chosen one raised, for a switch of two to four views
 *   (the rail's Chat and Code, the Board's Issues and Pull requests, a settings page's scope);
 *   with `fill` the tabs share the row equally and the raised key slides between them;
 * - `pills`: words on the surface, the chosen one on the pressed surface, for a row of panels;
 * - `underline`: words with a line under the chosen one, for steps of one form.
 *
 * The row is one stop of the Tab key: the chosen tab takes the focus, the arrow keys (in the
 * reading direction, wrapping round), Home and End move it. With `activation="auto"` moving the
 * focus chooses; with `manual` it does not, and Enter or Space chooses — for a choice that starts
 * work (a panel's first opening) or moves the window.
 */
export interface TabItem<T extends string = string> {
  id: T;
  label: ReactNode;
  /** Drawn before the label, coloured by the look while chosen. */
  icon?: ReactNode;
  title?: string;
  disabled?: boolean;
  /** The id of the panel the tab shows, for `aria-controls`. */
  controls?: string;
  /** The tab's own element id, for a panel's `aria-labelledby`. */
  elementId?: string;
  /** Hooks for tests and styles (`data-*`). */
  data?: Record<`data-${string}`, string>;
}

export type TabsLook = 'segmented' | 'pills' | 'underline';

export interface TabsProps<T extends string> {
  items: readonly TabItem<NoInfer<T>>[];
  /** The chosen tab, or null when none is. Its type is the type of every id. */
  value: T | null;
  onSelect(id: NoInfer<T>): void;
  /** What the row chooses, read out as its name. */
  label: string;
  look?: TabsLook;
  size?: 'sm' | 'md';
  /** Share the row's width equally (segmented only). */
  fill?: boolean;
  activation?: 'auto' | 'manual';
  /** Where the row sits (margins, width, scrolling); never its look. */
  className?: string;
  data?: Record<`data-${string}`, string>;
}

/**
 * The tab an arrow key, Home or End moves the focus to, or null for another key. The arrows follow
 * the reading direction and wrap around.
 */
export function tabAfterKey(key: string, current: number, count: number, rtl: boolean): number | null {
  if (key === 'Home') return 0;
  if (key === 'End') return count - 1;
  if (key !== 'ArrowLeft' && key !== 'ArrowRight') return null;
  const forward = (key === 'ArrowRight') !== rtl;
  return (current + (forward ? 1 : count - 1)) % count;
}

export function Tabs<T extends string>({
  items, value, onSelect, label, look = 'pills', size = 'md', fill = false, activation = 'auto', className, data,
}: TabsProps<T>) {
  const chosen = items.findIndex(item => item.id === value);
  // The one tab the Tab key lands on: the chosen one, else the first that can be chosen.
  const focusable = chosen >= 0 && !items[chosen].disabled ? chosen : items.findIndex(item => !item.disabled);

  const row = useRef<HTMLDivElement>(null);
  // A row that scrolls keeps its chosen tab in sight: a menu, a shortcut or the app itself can
  // choose one outside it, and a row that got narrower leaves the chosen one behind. Where every
  // tab fits nothing moves, so a row further up a page never pulls the page back to itself.
  useEffect(() => {
    const element = row.current;
    if (!element || chosen < 0) return;
    const show = () => {
      if (element.scrollWidth > element.clientWidth) {
        element.children[chosen]?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' });
      }
    };
    show();
    if (typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(show);
    observer.observe(element);
    return () => observer.disconnect();
  }, [chosen]);

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const tabs = Array.from(event.currentTarget.querySelectorAll<HTMLButtonElement>(':scope > [role="tab"]:not(:disabled)'));
    const current = tabs.indexOf(document.activeElement as HTMLButtonElement);
    if (current < 0) return;
    const rtl = getComputedStyle(event.currentTarget).direction === 'rtl';
    const next = tabAfterKey(event.key, current, tabs.length, rtl);
    if (next === null) return;
    event.preventDefault();
    tabs[next].focus();
    if (activation === 'auto') {
      const id = tabs[next].dataset.tabId as T | undefined;
      if (id !== undefined && id !== value) onSelect(id);
    }
  };

  const filled = fill && look === 'segmented';
  const style = filled ? ({ '--tab-count': items.length, '--tab-index': Math.max(chosen, 0) } as CSSProperties) : undefined;
  return (
    <div
      ref={row}
      role="tablist"
      aria-label={label}
      onKeyDown={onKeyDown}
      className={`app-tabs app-tabs--${look}${className ? ` ${className}` : ''}`}
      data-size={size === 'md' ? undefined : size}
      data-fill={filled ? '' : undefined}
      data-unchosen={filled && chosen < 0 ? '' : undefined}
      style={style}
      {...data}
    >
      {items.map((item, index) => (
        <button
          key={item.id}
          id={item.elementId}
          type="button"
          role="tab"
          className="app-tab"
          aria-selected={index === chosen}
          aria-controls={item.controls}
          tabIndex={index === focusable ? 0 : -1}
          disabled={item.disabled}
          title={item.title}
          data-tab-id={item.id}
          onClick={() => { if (item.id !== value) onSelect(item.id); }}
          {...item.data}
        >
          {item.icon}
          {item.label}
        </button>
      ))}
    </div>
  );
}
