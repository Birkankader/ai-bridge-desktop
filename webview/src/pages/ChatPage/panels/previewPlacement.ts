import { useEffect, useRef, type RefObject } from 'react';
import { MessageType } from '@/shared';

/** Where the preview is drawn: CSS pixels from the corner of the window's content. */
export interface PreviewPlace {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** How often the viewport is looked at while its panel is on screen. */
const WATCH_MS = 200;
/** How far inside the viewport's corners the "is something over it" samples are taken. */
const INSET = 6;

/**
 * Client rectangles are in the page's own pixels; the window places its web views in the window's.
 * They differ when the page is zoomed (Settings, Ctrl +/-) and the engine reports rectangles in the
 * zoomed page's units. The root element always spans the window, so the two widths give the factor,
 * whichever way the engine counts.
 */
function pageScale(): number {
  const root = document.documentElement.getBoundingClientRect().width;
  return root > 0 && window.innerWidth > 0 ? window.innerWidth / root : 1;
}

/**
 * Whether something of the app's is drawn over the viewport: a dialog, a menu, the command palette,
 * a toast, the rail's drawer. The page of a preview is a web view of its own laid over the
 * viewport, and such a view is always above this page, so it has to step aside for them. Asked of
 * the document itself (the preview is not part of it): at the middle and near each corner, the
 * topmost element must be the viewport or inside it.
 */
function isCovered(viewport: HTMLElement, rect: DOMRect): boolean {
  if (typeof document.elementFromPoint !== 'function') return false;
  const insetX = Math.min(INSET, rect.width / 2);
  const insetY = Math.min(INSET, rect.height / 2);
  const points: Array<[number, number]> = [
    [rect.left + rect.width / 2, rect.top + rect.height / 2],
    [rect.left + insetX, rect.top + insetY],
    [rect.right - insetX, rect.top + insetY],
    [rect.left + insetX, rect.bottom - insetY],
    [rect.right - insetX, rect.bottom - insetY],
  ];
  return points.some(([x, y]) => {
    const top = document.elementFromPoint(x, y);
    return top !== null && !viewport.contains(top);
  });
}

/**
 * Where the preview goes now, or null when it must not be drawn: the viewport has no area (its
 * panel is closed or another tab of the dock is in front), it is outside the window, or something
 * is over it.
 */
export function placeOf(viewport: HTMLElement | null): PreviewPlace | null {
  if (!viewport || !viewport.isConnected) return null;
  const rect = viewport.getBoundingClientRect();
  if (rect.width < 1 || rect.height < 1) return null;
  if (rect.right <= 0 || rect.bottom <= 0 || rect.left >= window.innerWidth || rect.top >= window.innerHeight) return null;
  if (isCovered(viewport, rect)) return null;
  const scale = pageScale();
  return {
    x: Math.max(0, Math.round(rect.left * scale)),
    y: Math.max(0, Math.round(rect.top * scale)),
    width: Math.round(rect.width * scale),
    height: Math.round(rect.height * scale),
  };
}

const samePlace = (a: PreviewPlace | null, b: PreviewPlace | null) =>
  a === b || (a !== null && b !== null && a.x === b.x && a.y === b.y && a.width === b.width && a.height === b.height);

/** A press on something that resizes (the dock's edge, a panel's grip): its cursor says so. */
function startsResize(target: EventTarget | null): boolean {
  if (!(target instanceof Element)) return false;
  return /resize/.test(getComputedStyle(target).cursor);
}

type Send = (type: MessageType, payload?: Record<string, unknown>) => Promise<unknown>;

/**
 * Keeps the window's preview over [viewport] while [active]: tells the core where the viewport is
 * whenever that changes, and to hide the preview while the viewport is away or covered. A drag that
 * resizes hides it for as long as the button is down, because a pointer over another web view no
 * longer reaches this page and the drag would stop there. Nothing is sent until there is a place
 * to tell: a preview starts hidden.
 */
export function usePreviewPlacement(viewport: RefObject<HTMLElement | null>, active: boolean, send: Send): void {
  const sent = useRef<PreviewPlace | null>(null);
  // Not a dependency of the effect: a new `send` must not hide the preview and show it again.
  const sender = useRef(send);
  sender.current = send;

  useEffect(() => {
    let resizing = false;
    const tell = (place: PreviewPlace | null) => {
      if (samePlace(place, sent.current)) return;
      sent.current = place;
      // A lost message is made up for by the next look.
      void sender.current(MessageType.SET_PREVIEW_BOUNDS, place ? { ...place } : { hidden: true }).catch(() => {
        sent.current = null;
      });
    };
    if (!active) {
      tell(null);
      return;
    }
    const look = () => tell(resizing ? null : placeOf(viewport.current));
    // After the frame that follows: a menu a press opens is in the document by then.
    const soon = () => { requestAnimationFrame(look); };
    const down = (event: PointerEvent) => {
      if (startsResize(event.target)) resizing = true;
      soon();
    };
    const up = () => {
      resizing = false;
      soon();
    };
    look();
    const timer = window.setInterval(look, WATCH_MS);
    const observer = typeof ResizeObserver === 'function' ? new ResizeObserver(look) : null;
    if (viewport.current) observer?.observe(viewport.current);
    window.addEventListener('resize', look);
    window.addEventListener('pointerdown', down, true);
    window.addEventListener('pointerup', up, true);
    window.addEventListener('pointercancel', up, true);
    window.addEventListener('keydown', soon, true);
    return () => {
      window.clearInterval(timer);
      observer?.disconnect();
      window.removeEventListener('resize', look);
      window.removeEventListener('pointerdown', down, true);
      window.removeEventListener('pointerup', up, true);
      window.removeEventListener('pointercancel', up, true);
      window.removeEventListener('keydown', soon, true);
      tell(null);
    };
  }, [active, viewport]);
}
