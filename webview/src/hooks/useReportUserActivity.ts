import { useEffect } from 'react';
import { MessageType } from '@/shared';

/** The bridge's fire-and-forget send (`sendRaw` of the bridge context). */
type SendRaw = (type: string, payload?: Record<string, unknown>) => boolean;

/** At most one report per this long: the core needs to know about a quarter of an hour, not a click. */
export const REPORT_INTERVAL_MS = 60_000;

/** What counts as the person using the window. A pointer move counts: someone reading moves the mouse. */
const EVENTS = ['keydown', 'pointerdown', 'pointermove', 'wheel', 'touchstart'] as const;

/**
 * Tells the core when the person uses this window (REPORT_USER_ACTIVITY), at most once per
 * {@link REPORT_INTERVAL_MS}: the first use reports at once, later ones when the interval has passed. The
 * automatic update install waits until nobody has used any window for a quarter of an hour, and one that is
 * downloading gives way. Opening or reloading a window is not use: nothing is sent until the person acts.
 * It takes the bridge's parts from the caller, which already has the bridge context.
 */
export function useReportUserActivity(isConnected: boolean, sendRaw: SendRaw | undefined): void {
  useEffect(() => {
    if (!isConnected || !sendRaw) return undefined;
    let last = Number.NEGATIVE_INFINITY;
    const used = () => {
      const now = Date.now();
      if (now - last < REPORT_INTERVAL_MS) return;
      last = now;
      sendRaw(MessageType.REPORT_USER_ACTIVITY);
    };
    const options: AddEventListenerOptions = { capture: true, passive: true };
    for (const event of EVENTS) window.addEventListener(event, used, options);
    return () => {
      for (const event of EVENTS) window.removeEventListener(event, used, options);
    };
  }, [isConnected, sendRaw]);
}
