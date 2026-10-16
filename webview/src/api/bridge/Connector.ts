// webview/src/api/bridge/Connector.ts

export type RawMessageHandler = (message: IPCMessage) => void;
export type ConnectionChangeHandler = (connected: boolean) => void;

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
}
