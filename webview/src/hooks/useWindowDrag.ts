import { useEffect } from 'react';
import { getAdapter } from '@/adapters';

/**
 * What a pointer on a title bar does not drag or maximize: a real control, a
 * chip, or anything marked `data-no-window-drag`. Everything else inside a
 * `[data-window-drag]` region is empty space.
 */
const NOT_DRAGGABLE = [
  'button',
  'a',
  'input',
  'textarea',
  'select',
  'summary',
  '[contenteditable="true"]',
  '[role="button"]',
  '[data-no-window-drag]',
].join(', ');

/**
 * How close a second press must follow the first to be a double click: the
 * Windows defaults (500 ms, a 4 px square). Used when the page cannot count the
 * clicks itself, which is the usual case here (see `isSecondPress`).
 */
export const DOUBLE_PRESS_MS = 500;
export const DOUBLE_PRESS_PX = 4;

/** The drag region the event is in, or null when it is not in one. */
function dragRegion(event: Event): Element | null {
  const target = event.target instanceof Element ? event.target : null;
  if (!target || target.closest(NOT_DRAGGABLE)) return null;
  return target.closest('[data-window-drag]');
}

type Press = { at: number; x: number; y: number };

/**
 * A frameless window's title bar: a press on empty space in `[data-window-drag]`
 * drags the window, a second press soon after maximizes or restores it.
 * Installed only when the window draws its own frame, so a decorated window
 * keeps the OS behaviour.
 *
 * The double click is read from the presses, never from `dblclick`: the first
 * press hands the mouse to the OS move loop, which takes the button's release,
 * so the page never sees a click and the browser never fires `dblclick`. The
 * second press does reach the page once the loop has ended; it counts as a
 * double click when the browser says so (`detail === 2`) or when it lands
 * within the OS double-click time and distance of the first.
 *
 * The press is captured before anything else: a chip or button never starts a
 * drag, and the page's own handlers still see the event.
 */
export function useWindowDrag(enabled: boolean): void {
  useEffect(() => {
    if (!enabled) return;
    let last: Press | null = null;
    const isSecondPress = (event: PointerEvent, now: number): boolean => {
      if (event.detail === 2) return true;
      if (!last || event.detail > 2) return false;
      return now - last.at <= DOUBLE_PRESS_MS
        && Math.abs(event.screenX - last.x) <= DOUBLE_PRESS_PX
        && Math.abs(event.screenY - last.y) <= DOUBLE_PRESS_PX;
    };
    const onPointerDown = (event: PointerEvent) => {
      if (event.button !== 0 || !dragRegion(event)) return;
      const now = Date.now();
      if (isSecondPress(event, now)) {
        // A third press starts over: it drags, and a fourth maximizes again.
        last = null;
        // Keeps the double press from selecting the title's text.
        event.preventDefault();
        getAdapter().windowToggleMaximize().catch(() => {});
        return;
      }
      last = { at: now, x: event.screenX, y: event.screenY };
      void getAdapter().windowStartDragging();
    };
    document.addEventListener('pointerdown', onPointerDown, true);
    return () => {
      document.removeEventListener('pointerdown', onPointerDown, true);
    };
  }, [enabled]);
}
