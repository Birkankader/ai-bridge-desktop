import { useEffect } from 'react';
import { getBridge } from '@/api/bridge/Bridge';
import { resolvePanelId } from '@/api/bridge/resolvePanelId';
import { MessageType } from '@/shared';

/**
 * Report this window as the last-focused one so the host routes window-scoped
 * pushes to only this window instead of broadcasting to every open window sharing a
 * workingDir.
 *
 * Fire-and-forget over `sendRaw`: the host does not ACK PANEL_FOCUSED, so a
 * request/response send would just time out. sendRaw returns false (drops the
 * message) while disconnected — the connection-ready re-report below (and any later
 * focus event) covers a window that opened already-focused before the connection was up.
 *
 * Mounted once at the app level; cleans up its listeners on unmount.
 */
export function usePanelFocusReporter(): void {
  useEffect(() => {
    const bridge = getBridge();
    const panelId = resolvePanelId();

    const report = () => {
      try {
        bridge.sendRaw({
          type: MessageType.PANEL_FOCUSED,
          payload: { panelId },
          timestamp: Date.now(),
        });
      } catch {
        // sendRaw does not throw while disconnected (it returns false); this guards
        // getBridge(). A later focus event or the connection-ready handler
        // re-reports, so losing one ping is harmless.
      }
    };

    // A single reporter fired by every "this window became active" signal. Window 'focus'
    // alone can miss a switch between two already-visible windows, which would leave
    // lastFocused stuck on the last-OPENED one. focusin (an input/element gained focus) and
    // pointerdown (a click anywhere in the window) catch that switch, so pushes follow the
    // window the user actually interacted with.
    const onFocus = () => report();
    window.addEventListener('focus', onFocus);
    document.addEventListener('focusin', onFocus);
    document.addEventListener('pointerdown', onFocus);

    // Re-assert focus on connect while focused so a window that opened
    // already-focused before the connection was ready still registers.
    const unsubscribe = bridge.onConnectionChange((connected) => {
      if (connected && document.hasFocus()) report();
    });

    // A window that opens already-focused registers immediately.
    if (document.hasFocus()) report();

    return () => {
      window.removeEventListener('focus', onFocus);
      document.removeEventListener('focusin', onFocus);
      document.removeEventListener('pointerdown', onFocus);
      unsubscribe();
    };
  }, []);
}
