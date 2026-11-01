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

/** The drag region the event is in, or null when it is not in one. */
function dragRegion(event: Event): Element | null {
  const target = event.target instanceof Element ? event.target : null;
  if (!target || target.closest(NOT_DRAGGABLE)) return null;
  return target.closest('[data-window-drag]');
}

/**
 * A frameless window's title bar: a press on empty space in `[data-window-drag]`
 * drags the window, a double click maximizes or restores it. Installed only when
 * the window draws its own frame, so a decorated window keeps the OS behaviour.
 *
 * The press is captured before anything else: a chip or button never starts a
 * drag, and the page's own handlers still see the event.
 */
export function useWindowDrag(enabled: boolean): void {
  useEffect(() => {
    if (!enabled) return;
    const onPointerDown = (event: PointerEvent) => {
      if (event.button !== 0 || !dragRegion(event)) return;
      void getAdapter().windowStartDragging();
    };
    const onDoubleClick = (event: MouseEvent) => {
      if (!dragRegion(event)) return;
      getAdapter().windowToggleMaximize().catch(() => {});
    };
    document.addEventListener('pointerdown', onPointerDown, true);
    document.addEventListener('dblclick', onDoubleClick);
    return () => {
      document.removeEventListener('pointerdown', onPointerDown, true);
      document.removeEventListener('dblclick', onDoubleClick);
    };
  }, [enabled]);
}
