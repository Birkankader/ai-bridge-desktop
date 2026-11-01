import { useEffect } from 'react';
import { getAdapter } from '@/adapters';
import { useBridgeConnected } from './useBridgeConnected';

/**
 * Tells the host that this page has painted, so it can show the window it
 * opened hidden. Runs once the IPC connection is up and after the first commit,
 * which is after the browser has painted the initial frame: no white window is
 * ever on screen, and the restore logic keeps its own placement because the
 * window already has it. The host shows the window anyway if this never comes.
 */
export function useWindowReady(): void {
  const connected = useBridgeConnected();
  useEffect(() => {
    if (!connected) return;
    const frame = requestAnimationFrame(() => {
      void getAdapter().windowReady();
    });
    return () => cancelAnimationFrame(frame);
  }, [connected]);
}
