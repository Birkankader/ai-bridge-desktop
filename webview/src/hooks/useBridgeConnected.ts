import { useEffect, useState } from 'react';
import { getBridge } from '@/api/bridge/Bridge';

/**
 * Whether the IPC connection is up, read from the bridge itself rather than from
 * the React provider. The window-level components (title bar, theme, first
 * paint) are mounted outside the chat providers in a test as well as in the app,
 * and they must not require one to render.
 */
export function useBridgeConnected(): boolean {
  const bridge = getBridge();
  const [connected, setConnected] = useState(bridge.isConnected);
  useEffect(() => bridge.onConnectionChange(setConnected), [bridge]);
  return connected;
}
