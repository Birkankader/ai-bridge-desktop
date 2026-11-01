import { useEffect, useRef } from 'react';
import { getAdapter } from '@/adapters';

/**
 * The window's taskbar while a turn runs: an indeterminate progress bar, cleared
 * when the turn stops. A run that is not in front asks for attention when it
 * starts waiting for an answer or when it finishes; the host asks the OS only
 * for a window that is not focused, and the OS stops when the window comes
 * forward. This never sends a notification: `show_notification` already covers
 * the same moments, and two notices for one event is one too many.
 *
 * The first report of a mount sets progress and nothing else: a window opened
 * on a running chat did not just start waiting.
 */
export function useTaskbarState(running: boolean, waiting: boolean): void {
  const previous = useRef<{ running: boolean; waiting: boolean } | null>(null);
  useEffect(() => {
    const before = previous.current;
    previous.current = { running, waiting };
    if (!before) {
      getAdapter().setTaskbarState(running, false);
      return;
    }
    const startedWaiting = waiting && !before.waiting;
    const finished = before.running && !running;
    getAdapter().setTaskbarState(running, startedWaiting || finished);
  }, [running, waiting]);
}
