// webview/src/api/bridge/KotlinConnector.ts

import {
  IDLE_RECONNECT_STATUS,
  type Connector,
  type RawMessageHandler,
  type ConnectionChangeHandler,
  type ReconnectStatus,
  type ReconnectStatusHandler,
} from './Connector';

const CONNECT_TIMEOUT_MS = 30_000;

export class KotlinConnector implements Connector {
  private connected = false;
  private messageHandlers = new Set<RawMessageHandler>();
  private connectionChangeHandlers = new Set<ConnectionChangeHandler>();
  private cleanupFn: (() => void) | null = null;

  get isConnected(): boolean {
    return this.connected;
  }

  /** The Kotlin bridge has no socket to retry; status is always idle. */
  readonly reconnectStatus: ReconnectStatus = IDLE_RECONNECT_STATUS;

  onReconnectStatusChange(_handler: ReconnectStatusHandler): () => void {
    return () => {};
  }

  retryNow(): void {}

  async connect(): Promise<void> {
    if (this.connected) return;

    const setup = () => {
      console.log('[KotlinConnector] Setting up Kotlin bridge');
      this.connected = true;
      this.notifyConnectionChange(true);

      // Register the callback for Kotlin -> WebView messages
      window.dispatchKotlinMessage = (msg: IPCMessage) => {
        this.messageHandlers.forEach(handler => {
          try {
            handler(msg);
          } catch (error) {
            console.error('[KotlinConnector] Error in message handler:', error);
          }
        });
      };
    };

    // If window.kotlinBridge already exists, set up immediately
    if (window.kotlinBridge) {
      setup();
      return;
    }

    // Wait for the kotlinBridgeReady event (30-second timeout)
    return new Promise<void>((resolve, reject) => {
      let resolved = false;

      const complete = () => {
        if (resolved) return;
        resolved = true;
        window.removeEventListener('kotlinBridgeReady', handleBridgeReady);
        clearTimeout(timeoutId);
        setup();
        resolve();
      };

      const handleBridgeReady = () => {
        console.log('[KotlinConnector] Received kotlinBridgeReady event');
        if (window.kotlinBridge) {
          complete();
        }
      };

      const timeoutId = setTimeout(() => {
        if (resolved) return;
        resolved = true;
        window.removeEventListener('kotlinBridgeReady', handleBridgeReady);
        this.cleanupFn = null;
        reject(new Error(`Kotlin bridge not ready within ${CONNECT_TIMEOUT_MS}ms`));
      }, CONNECT_TIMEOUT_MS);

      window.addEventListener('kotlinBridgeReady', handleBridgeReady);

      // Register cleanup (removes the listener on disconnect)
      this.cleanupFn = () => {
        if (!resolved) {
          resolved = true;
          clearTimeout(timeoutId);
        }
        window.removeEventListener('kotlinBridgeReady', handleBridgeReady);
      };

      // Check again after registering the event (avoids a race condition)
      if (window.kotlinBridge) {
        complete();
      }
    });
  }

  disconnect(): void {
    this.cleanupFn?.();
    this.cleanupFn = null;
    window.dispatchKotlinMessage = undefined;
    this.connected = false;
    this.notifyConnectionChange(false);
  }

  send(message: IPCMessage): void {
    if (!window.kotlinBridge?.send) {
      throw new Error('Kotlin bridge is not available');
    }
    window.kotlinBridge.send(message);
  }

  onMessage(handler: RawMessageHandler): () => void {
    this.messageHandlers.add(handler);
    return () => {
      this.messageHandlers.delete(handler);
    };
  }

  onConnectionChange(handler: ConnectionChangeHandler): () => void {
    this.connectionChangeHandlers.add(handler);
    return () => {
      this.connectionChangeHandlers.delete(handler);
    };
  }

  async ensureReady(): Promise<void> {
    if (this.connected) return;
    await this.connect();
  }

  private notifyConnectionChange(connected: boolean): void {
    this.connectionChangeHandlers.forEach(handler => {
      try {
        handler(connected);
      } catch (error) {
        console.error('[KotlinConnector] Error in connection change handler:', error);
      }
    });
  }
}
