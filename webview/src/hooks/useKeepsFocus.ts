import { useLayoutEffect, useRef, type RefObject } from 'react';

/**
 * A control that is disabled while it saves loses the keyboard to the page, and the next Space or
 * arrow scrolls the page instead. This gives the control the keyboard back as it is enabled again,
 * unless the person has moved on meanwhile. A control used with the mouse is left alone: it showed
 * no focus ring and must not get one now.
 */
export function useKeepsFocus(control: RefObject<HTMLElement>, disabled: boolean): void {
  const had = useRef(false);
  useLayoutEffect(() => {
    const element = control.current;
    if (!element) return;
    if (disabled) {
      // The browser takes the focus away when it next draws; here the control still has it.
      had.current = element.matches(':focus-visible');
      return;
    }
    if (had.current && document.activeElement === document.body) element.focus({ preventScroll: true });
    had.current = false;
  }, [control, disabled]);
}
