import { useCallback, useSyncExternalStore } from 'react';
import { getBridge } from '../api/bridge/Bridge';
import type { ReconnectStatus } from '../api/bridge/Connector';

/**
 * Where the automatic reconnect stands, and a way to skip its wait.
 *
 * Deliberately not part of useBridge(): the status changes on every attempt, and
 * useBridge feeds BridgeContext, so every consumer of the context would re-render each
 * time. Only the connection banner reads this. `useSyncExternalStore` needs a snapshot
 * that stays the same object until it changes, which the connector guarantees.
 */
export function useReconnectStatus(): { status: ReconnectStatus; retryNow: () => void } {
  const bridge = getBridge();
  const subscribe = useCallback((onChange: () => void) => bridge.onReconnectStatusChange(onChange), [bridge]);
  const status = useSyncExternalStore(subscribe, () => bridge.reconnectStatus, () => bridge.reconnectStatus);
  const retryNow = useCallback(() => bridge.retryNow(), [bridge]);
  return { status, retryNow };
}
