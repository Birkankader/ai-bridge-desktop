import { useDeferredValue, useSyncExternalStore } from 'react';

/**
 * Dispatched by a host that tells the page it was shown or hidden without the document
 * knowing; Page Visibility is the signal everywhere else. (The desktop host does not send it.)
 */
export const PANEL_VISIBILITY_EVENT = 'ai-bridge-panel-visibility';

export function isPageActive(): boolean {
  return !document.hidden
    && (window as Window & { __AI_BRIDGE_PANEL_VISIBLE__?: boolean }).__AI_BRIDGE_PANEL_VISIBLE__ !== false;
}

const listeners = new Set<() => void>();
function notify() { listeners.forEach(listener => listener()); }
function subscribe(listener: () => void) {
  if (listeners.size === 0) {
    document.addEventListener('visibilitychange', notify);
    window.addEventListener(PANEL_VISIBILITY_EVENT, notify);
  }
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
    if (listeners.size === 0) {
      document.removeEventListener('visibilitychange', notify);
      window.removeEventListener(PANEL_VISIBILITY_EVENT, notify);
    }
  };
}

/** One native/document listener pair for the whole page; no idle polling. */
export function usePageActivity(): boolean {
  return useSyncExternalStore(subscribe, isPageActive, () => true);
}

/**
 * Page activity for the expensive presentation work (the transcript and its
 * messages). A store update is always rendered synchronously, so waking a long
 * chat used to block the first frame after a tab switch or restore — the panel
 * showed its stale, stretched bitmap until the whole catch-up render finished.
 * Deferring it lets that first frame paint the retained DOM immediately; the
 * catch-up runs as interruptible background work right after.
 */
export function useDeferredPageActivity(): boolean {
  return useDeferredValue(usePageActivity());
}
