// webview/src/api/bridge/Connector.ts

export type RawMessageHandler = (message: IPCMessage) => void;
export type ConnectionChangeHandler = (connected: boolean) => void;

/** Where the automatic reconnect stands. Always a complete snapshot, never a partial update. */
export interface ReconnectStatus {
  /** Consecutive failed attempts since the last successful open (0 while connected). */
  attempt: number;
  /** Epoch ms of the scheduled retry, or null when none is scheduled. */
  nextAttemptAt: number | null;
  /** An attempt (token wait or socket handshake) is in flight. */
  connecting: boolean;
}

/** Nothing to retry: connected, never connected, or deliberately disconnected. */
export const IDLE_RECONNECT_STATUS: ReconnectStatus = Object.freeze({ attempt: 0, nextAttemptAt: null, connecting: false });

export type ReconnectStatusHandler = (status: ReconnectStatus) => void;

export interface Connector {
  /**
   * Establish the connection. KotlinConnector: checks bridge ready, WebSocketConnector: waits for WS open.
   * Resolves immediately if already connected.
   */
  connect(): Promise<void>;

  /**
   * Disconnect (prevents reconnection).
   * WebSocket: onclose=null then close(), Kotlin: dispatchKotlinMessage=undefined
   */
  disconnect(): void;

  /**
   * Send a message. Throws if called while not connected.
   */
  send(message: IPCMessage): void;

  /**
   * Register an incoming message handler. Returns: an unsubscribe function.
   * Multiple handlers can be registered (Set-based).
   */
  onMessage(handler: RawMessageHandler): () => void;

  /**
   * Current connection state.
   */
  readonly isConnected: boolean;

  /**
   * Register a connection-state change callback. Returns: an unsubscribe function.
   */
  onConnectionChange(handler: ConnectionChangeHandler): () => void;

  /**
   * Wait until the connection is ready. Resolves immediately if already connected, otherwise waits until connected.
   * Used by Bridge to wait for the connection before sending.
   */
  ensureReady(): Promise<void>;

  /**
   * Where the automatic reconnect stands. A stable object: it is replaced only when a field
   * changes, so it can back a React external-store snapshot.
   */
  readonly reconnectStatus: ReconnectStatus;

  /**
   * Register a reconnect-status change callback. Returns: an unsubscribe function.
   */
  onReconnectStatusChange(handler: ReconnectStatusHandler): () => void;

  /**
   * Attempt to reconnect now, skipping the wait. No-op while connected, connecting or disposed.
   */
  retryNow(): void;
}
