import { useCallback, useEffect, useMemo, useState } from 'react';
import { getBridge } from '../api/bridge/Bridge';

type MessageHandler = (message: IPCMessage) => void;

interface UseBridgeReturn {
  isConnected: boolean;
  send: <T = unknown>(type: string, payload?: Record<string, unknown>, options?: { timeout?: number }) => Promise<T>;
  /**
   * Fire-and-forget. For streams the backend does not ack — see the impl note.
   * Returns false (never throws) when the message was dropped because the connection is down.
   */
  sendRaw: (type: string, payload?: Record<string, unknown>) => boolean;
  subscribe: (type: string, handler: MessageHandler) => () => void;
  lastError: Error | null;
}

/**
 * React wrapper hook for the Bridge singleton.
 *
 * Responsibilities:
 * 1. Sync Bridge.isConnected into React state
 * 2. Sync Bridge.lastError into React state
 * 3. Delegate Bridge.request() as send and Bridge.subscribe() as subscribe
 *
 * Return type is 100% identical to the former useBridge() -> no consumer changes needed.
 */
export function useBridge(): UseBridgeReturn {
  const bridge = getBridge();

  const [isConnected, setIsConnected] = useState(bridge.isConnected);
  const [lastError, setLastError] = useState<Error | null>(bridge.lastError);

  // Bridge connection-state change -> sync React state
  useEffect(() => {
    const unsubscribe = bridge.onConnectionChange((connected) => {
      setIsConnected(connected);
      if (connected) {
        setLastError(null);
      }
    });

    // Sync the initial value (in case the Bridge is already connected)
    setIsConnected(bridge.isConnected);

    return unsubscribe;
  }, [bridge]);

  // send: delegates to Bridge.request() + updates lastError on error
  const send = useCallback(
    async <T = unknown>(type: string, payload: Record<string, unknown> = {}, options?: { timeout?: number }): Promise<T> => {
      try {
        return await bridge.request<T>(type, payload, options);
      } catch (error) {
        const err = error instanceof Error ? error : new Error(String(error));
        setLastError(err);
        throw error;
      }
    },
    [bridge]
  );

  // sendRaw: one-way send that does not wait for a response.
  //
  // send() attaches a requestId and waits up to 30 seconds for an ACK, so using it for a
  // stream sent several times per second that needs no reply (like dictation audio) piles up
  // unanswered requests until the bridge clogs. Such flows use this instead.
  //
  // It returns false when the message was dropped (connection down). Callers that
  // cannot afford to lose it check the result; the rest may ignore it.
  const sendRaw = useCallback(
    (type: string, payload?: Record<string, unknown>): boolean => {
      return bridge.sendRaw({ type, payload: payload ?? {}, timestamp: Date.now() });
    },
    [bridge]
  );

  // subscribe: delegates directly to Bridge.subscribe()
  const subscribe = useCallback(
    (type: string, handler: MessageHandler): (() => void) => {
      return bridge.subscribe(type, handler);
    },
    [bridge]
  );

  // Stabilize the returned object so consumers using `bridge` as a useEffect
  // dependency (e.g. ChatInput's native-drop subscription) don't re-attach
  // listeners every render. send/subscribe are already useCallback-stable.
  return useMemo(
    () => ({ isConnected, send, sendRaw, subscribe, lastError }),
    [isConnected, send, sendRaw, subscribe, lastError],
  );
}
