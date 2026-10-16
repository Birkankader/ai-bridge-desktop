import { useCallback, useSyncExternalStore } from 'react';
import { usePageActivity } from '@/pages/ChatPage/performance/usePageActivity';
import { useMessageActivity } from '@/pages/ChatPage/performance/MessageActivityContext';

const listeners = new Set<() => void>();
let now = Date.now();
let timer: ReturnType<typeof setInterval> | undefined;
function subscribe(listener: () => void) {
  listeners.add(listener);
  if (!timer) {
    now = Date.now();
    timer = setInterval(() => {
      now = Date.now();
      listeners.forEach(notify => notify());
    }, 1000);
  }
  listener();
  return () => {
    listeners.delete(listener);
    if (!listeners.size && timer) {
      clearInterval(timer);
      timer = undefined;
    }
  };
}
const snapshot = () => now;

/**
 * Re-render every second while `active` so a live duration display keeps
 * ticking. Shared by the Background tasks panel's cards and
 * AgentTranscriptModal's header (issue #347 follow-up) so both read the same
 * running-duration clock.
 */
export function useNow(active: boolean): number {
  const visible = usePageActivity();
  const messageActive = useMessageActivity();
  const subscribeWhileActive = useCallback(
    (listener: () => void) => active && visible && messageActive ? subscribe(listener) : () => {},
    [active, visible, messageActive],
  );
  return useSyncExternalStore(subscribeWhileActive, snapshot, snapshot);
}
