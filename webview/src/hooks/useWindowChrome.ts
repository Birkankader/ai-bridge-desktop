import { useEffect, useState } from 'react';
import { getAdapter } from '@/adapters';
import { getBridge } from '@/api/bridge/Bridge';
import type { WindowChrome } from '@/adapters/HostAdapter';
import { MessageType } from '@/shared';
import { useBridgeConnected } from './useBridgeConnected';

/**
 * What this window's frame is: whether the app draws its own title bar, whether
 * the window is maximized, and which OS names its file manager. The core answers
 * it (`GET_WINDOW_CHROME`); the page never sniffs a user agent for it.
 *
 * The maximize state follows the real window afterwards: the host pushes
 * `WINDOW_STATE_CHANGED` when a snap, the keyboard or the app's own button
 * changes it. Null until the first answer.
 */
export function useWindowChrome(): WindowChrome | null {
  const connected = useBridgeConnected();
  const [chrome, setChrome] = useState<WindowChrome | null>(null);

  useEffect(() => {
    if (!connected) return;
    let alive = true;
    getAdapter()
      .windowChrome()
      .then((reply) => {
        const value = reply as unknown as WindowChrome | null;
        if (!alive || !value) return;
        setChrome({
          decorated: value.decorated === true,
          maximized: value.maximized === true,
          platform: value.platform === 'macos' || value.platform === 'linux' ? value.platform : 'windows',
        });
      })
      .catch((error) => {
        // A host that cannot answer leaves the OS frame in place: no controls.
        console.error('[useWindowChrome] GET_WINDOW_CHROME failed:', error);
      });
    const stop = getBridge().subscribe(MessageType.WINDOW_STATE_CHANGED, (message) => {
      const maximized = message.payload?.maximized;
      if (typeof maximized === 'boolean') {
        setChrome((current) => (current ? { ...current, maximized } : current));
      }
    });
    return () => {
      alive = false;
      stop();
    };
  }, [connected]);

  return chrome;
}
