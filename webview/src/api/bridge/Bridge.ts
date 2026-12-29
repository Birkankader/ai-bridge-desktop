// webview/src/api/bridge/Bridge.ts

import type { Connector, ConnectionChangeHandler } from './Connector';
import { TauriConnector } from './TauriConnector';
import { RemoteConnector } from './RemoteConnector';
import { readRemoteToken } from './remoteSession';
import { isDesktop, isRemotePage } from '../../config/environment';
import { MessageType } from '@/shared';

const DEFAULT_REQUEST_TIMEOUT_MS = 30_000;
export const LOGIN_REQUEST_TIMEOUT_MS = 300_000;
/**
 * Installing or updating a global npm package downloads + links, which routinely
 * runs past the 30s default — and the host itself allows 180s. Waiting less
 * than the host does means a slow-but-successful install, or a failing one
 * still producing its error, times out on this side first and the user sees a
 * silent stall instead of the result. Give it a margin over the host budget.
 */
export const INSTALL_REQUEST_TIMEOUT_MS = 300_000;
/**
 * Native pickers (OPEN_FOLDER_DIALOG, PICK_FILES) wait on the user, not on a
 * program, so the 30s default would cut off anyone who takes a moment to find the
 * folder. A margin over the host's 10-minute dialog budget so the host answers
 * first and the user sees its result rather than a client-side timeout.
 */
export const DIALOG_REQUEST_TIMEOUT_MS = 11 * 60_000;

type MessageHandler = (message: IPCMessage) => void;

interface PendingRequest {
  resolve: (payload: unknown) => void;
  reject: (error: Error) => void;
  timeoutId: ReturnType<typeof setTimeout>;
  /** Its answer is not logged either. */
  quiet: boolean;
}

export class Bridge {
  private pending = new Map<string, PendingRequest>();
  private handlers = new Map<string, Set<MessageHandler>>();
  private connectionChangeHandlers = new Set<ConnectionChangeHandler>();
  private lastErrorValue: Error | null = null;

  constructor(private connector: Connector) {
    // Handle the Connector's incoming messages in the protocol layer
    this.connector.onMessage((message) => this.handleMessage(message));

    // Propagate the Connector's connection-state changes at the Bridge level too
    this.connector.onConnectionChange((connected) => {
      this.connectionChangeHandlers.forEach(handler => {
        try {
          handler(connected);
        } catch (error) {
          console.error('[Bridge] Error in connection change handler:', error);
        }
      });
    });
  }

  /**
   * Start the connection. Delegates to Connector.connect().
   */
  async connect(): Promise<void> {
    await this.connector.connect();
  }

  /**
   * Disconnect.
   */
  disconnect(): void {
    // Reject every pending request
    this.pending.forEach((pending, _requestId) => {
      clearTimeout(pending.timeoutId);
      pending.reject(new Error('Bridge disconnected'));
    });
    this.pending.clear();

    this.connector.disconnect();
  }

  get isConnected(): boolean {
    return this.connector.isConnected;
  }

  /**
   * BridgeClient-compatible alias. ClaudeCodeApi uses this.bridge.connected.
   */
  get connected(): boolean {
    return this.isConnected;
  }

  get lastError(): Error | null {
    return this.lastErrorValue;
  }

  /**
   * Request-response pattern. Generates a requestId + matches ACK/ERROR + 30-second timeout.
   *
   * Same behavior as the former useBridge.send():
   * - Generate a requestId and register it in the pending Map
   * - Send the message via connector.send()
   * - resolve(payload) on ACK, reject on ERROR
   * - reject after a 30-second timeout
   *
   * If not yet connected, waits via connector.ensureReady().
   */
  async request<T = unknown>(type: string, payload: Record<string, unknown> = {}, options?: { timeout?: number }): Promise<T> {
    const requestId = this.generateRequestId();
    const message: IPCMessage = {
      type,
      requestId,
      payload,
      timestamp: Date.now(),
    };

    // Asked many times a second while a match runs or someone walks: a line each would fill the log files.
    const quiet = type === MessageType.EXCHANGE_OFFICE_FOOSBALL_FRAME || type === MessageType.ROAM_IN_OFFICE;
    if (!quiet) console.log('[Bridge] Sending request:', type, requestId);

    // Wait if not yet connected (uses the interface method, no instanceof check)
    if (!this.connector.isConnected) {
      console.log('[Bridge] Waiting for connection...');
      try {
        await this.connector.ensureReady();
      } catch (error) {
        console.error('[Bridge] Connection wait failed:', error);
        throw new Error('No bridge available', { cause: error });
      }
    }

    const timeoutMs = options?.timeout ?? DEFAULT_REQUEST_TIMEOUT_MS;

    return new Promise<T>((resolve, reject) => {
      const timeoutId = setTimeout(() => {
        if (this.pending.has(requestId)) {
          this.pending.delete(requestId);
          const error = new Error(`Request ${requestId} (${type}) timed out`);
          console.error('[Bridge] Request timeout:', requestId, type);
          reject(error);
        }
      }, timeoutMs);

      // The ACK payload is the response the caller named as T.
      this.pending.set(requestId, { resolve: (value) => resolve(value as T), reject, timeoutId, quiet });

      try {
        this.connector.send(message);
      } catch (error) {
        this.pending.delete(requestId);
        clearTimeout(timeoutId);
        const err = error instanceof Error ? error : new Error(String(error));
        this.lastErrorValue = err;
        console.error('[Bridge] Error sending message:', error);
        reject(error);
      }
    });
  }

  /**
   * Subscribe to messages by type. ACKs, and ERRORs that carry a requestId, are handled
   * internally and never reach subscribers; an ERROR without any requestId does.
   * Returns: an unsubscribe function.
   */
  subscribe(type: string, handler: MessageHandler): () => void {
    console.debug('[Bridge] subscribe:', type);
    if (!this.handlers.has(type)) {
      this.handlers.set(type, new Set());
    }
    this.handlers.get(type)!.add(handler);

    return () => {
      this.handlers.get(type)?.delete(handler);
    };
  }

  /**
   * Fire-and-forget send without a requestId. Returns false (never throws) when the
   * connection is down or the transport refused the message; the message is dropped.
   * Callers that must not lose it check the result.
   */
  sendRaw(message: IPCMessage): boolean {
    if (!this.connector.isConnected) return false;
    try {
      this.connector.send(message);
      return true;
    } catch (error) {
      this.lastErrorValue = error instanceof Error ? error : new Error(String(error));
      console.warn('[Bridge] sendRaw failed:', message.type, error);
      return false;
    }
  }

  /**
   * Wait once for a message of the given type.
   * Implemented with subscribe + a timeout.
   */
  waitFor<T = unknown>(type: string, timeout = 30000): Promise<T> {
    return new Promise((resolve, reject) => {
      const timeoutId = setTimeout(() => {
        unsubscribe();
        reject(new Error(`Timeout waiting for ${type}`));
      }, timeout);

      const unsubscribe = this.subscribe(type, (message) => {
        clearTimeout(timeoutId);
        unsubscribe();
        resolve(message.payload as T);
      });
    });
  }

  /**
   * Register a connection-state change callback. Used by the useBridge() hook to sync React state.
   * Returns: an unsubscribe function.
   */
  onConnectionChange(handler: ConnectionChangeHandler): () => void {
    this.connectionChangeHandlers.add(handler);
    return () => {
      this.connectionChangeHandlers.delete(handler);
    };
  }

  // --- Private ---

  /**
   * Handle an incoming message.
   *
   * ACK/ERROR matching logic:
   * - ACK: looks up the requestId in message.requestId || message.payload.requestId
   * - ERROR: matched by message.requestId || message.payload.requestId, like ACK. An ERROR
   *   that names a request answers it and never reaches subscribers; one without any
   *   requestId is not tied to a request and still goes to the subscribers.
   * - Anything else: dispatched to the per-type subscription handlers
   */
  private handleMessage(message: IPCMessage): void {
    // Stream payloads already travel to subscribers unchanged. Logging them here
    // serializes every token/tool result again into LogForwarder and the log files.
    const answered = this.pending.get(String(message.requestId || message.payload?.requestId || ''));
    if (message.type !== MessageType.CLI_EVENT && message.type !== MessageType.ENGINE_EVENT && !answered?.quiet) {
      console.debug('[Bridge] Received message:', message.type, message.requestId ?? '');
    }

    // ACK handling
    if (message.type === MessageType.ACK) {
      const requestId = (message.requestId || message.payload?.requestId) as string;
      if (requestId) {
        const pending = this.pending.get(requestId);
        if (pending) {
          clearTimeout(pending.timeoutId);
          this.pending.delete(requestId);
          pending.resolve(message.payload);
        }
      }
      return;
    }

    // ERROR handling
    if (message.type === MessageType.ERROR) {
      const requestId = (message.requestId || message.payload?.requestId) as string | undefined;
      if (requestId) {
        const pending = this.pending.get(requestId);
        if (pending) {
          clearTimeout(pending.timeoutId);
          this.pending.delete(requestId);
          pending.reject(new Error(String(message.payload?.error || message.payload?.message || 'Unknown error')));
        }
        return; // an addressed ERROR answers a request; it never reaches subscribers
      }
    }

    // Dispatch to per-type handlers
    const handlers = this.handlers.get(message.type);
    if (handlers) {
      handlers.forEach(handler => {
        try {
          handler(message);
        } catch (error) {
          console.error('[Bridge] Error in message handler:', error);
        }
      });
    }
  }

  private generateRequestId(): string {
    return `${Date.now()}-${Math.random().toString(36).substr(2, 9)}`;
  }
}

// --- Singleton ---

let bridgeInstance: Bridge | null = null;

/**
 * Create/access the Bridge singleton.
 *
 * In a window the transport is TauriConnector, Tauri IPC to the Rust host: no server and no socket.
 * On a page the app served to a paired device it is RemoteConnector, a WebSocket to the same host.
 * Anywhere else main.tsx shows a notice and never gets here.
 *
 * This function can be called at module level (outside React). Nothing is lost when it is: IPC
 * does not drop, and the remote page loads again when its socket returns.
 */
export function getBridge(): Bridge {
  if (!bridgeInstance) {
    const remote = isRemotePage();
    const connector: Connector = remote ? new RemoteConnector() : new TauriConnector();

    bridgeInstance = new Bridge(connector);

    // Start connecting (async, fire-and-forget): registers the ipc-push listener and announces the client.
    // A page Tauri does not host has no host to connect to: its bridge stays unconnected, and a request
    // sent through it fails with 'No bridge available'.
    // Nor does a device that has no key yet: modules ask for the bridge as they load, before the pairing
    // page is drawn, and a connection without a key loads the page again, without end.
    if (isDesktop() || (remote && readRemoteToken())) {
      bridgeInstance.connect().catch((error) => {
        console.error('[Bridge] Initial connection failed:', error);
      });
    }
  }
  return bridgeInstance;
}

/**
 * Stop an existing page's connection without creating another singleton.
 * Keeping the disconnected instance prevents late React/query callbacks during
 * page teardown from starting a fresh connection through getBridge().
 */
export function disconnectBridge(): void {
  bridgeInstance?.disconnect();
}

/**
 * For tests: reset the singleton.
 */
export function resetBridge(): void {
  if (bridgeInstance) {
    bridgeInstance.disconnect();
    bridgeInstance = null;
  }
}
