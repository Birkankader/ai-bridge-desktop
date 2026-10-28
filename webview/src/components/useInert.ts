import { useLayoutEffect } from 'react';

/**
 * Make [target] inert while [enabled]: it stops taking clicks, focus and screen
 * reader attention, which is what a modal layer over it means (the review sheet
 * over the shell, the narrow drawer over the conversation). Whatever is not
 * inside [target] keeps working, so toasts and menus drawn outside it do.
 *
 * Declare it before the layer hook that goes with it, on purpose. On the way out
 * the layer hook puts focus back on whoever opened the layer, which only works
 * once that element is no longer inert; effect cleanups run in declaration
 * order, so this one lifts the inert first. It also takes the opener before the
 * layer moves focus into itself, and gives focus back to it after lifting.
 */
export function useInert(target: () => Element | null, enabled = true): void {
  useLayoutEffect(() => {
    if (!enabled) return;
    const opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const element = target();
    const alreadyInert = element?.hasAttribute('inert') ?? false;
    element?.setAttribute('inert', '');
    return () => {
      if (!alreadyInert) element?.removeAttribute('inert');
      if (opener?.isConnected) opener.focus();
    };
    // `target` is read once per enable: callers pass an inline lookup.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [enabled]);
}
