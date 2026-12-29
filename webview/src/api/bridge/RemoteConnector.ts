// webview/src/api/bridge/RemoteConnector.ts

import type { Connector, RawMessageHandler, ConnectionChangeHandler } from './Connector';
import {
  REMOTE_AUTH_SUBPROTOCOL,
  checkRemoteToken,
  clearRemoteToken,
  forgetRemoteClientId,
  readRemoteToken,
  remoteClientId,
} from './remoteSession';
import { setRemoteContentHidden } from './remoteContent';
import { MessageType } from '@/shared';

/** The close codes of `desktop/src-tauri/src/remote`. */
export const REMOTE_CLOSE_REVOKED = 4401;
export const REMOTE_CLOSE_TAKEN_OVER = 4409;

/** Fired on `window` when the computer refuses something a page here asked for, with `{ code }`. */
export const REMOTE_REFUSED_EVENT = 'ai-bridge-remote-refused';

const FIRST_RETRY_MS = 1_000;
const LAST_RETRY_MS = 30_000;

export interface RemoteConnectorOptions {
  createSocket?: (url: string, protocols: string[]) => WebSocket;
  check?: (token: string) => Promise<'ok' | 'refused' | 'unreachable'>;
  reload?: () => void;
}

/**
 * The transport of a page on a paired device: one WebSocket to the app on the user's computer, carrying
 * the same envelopes as TauriConnector. The connection's name is in the URL and the key is in the
 * subprotocol list, because a browser lets a page set nothing else on a WebSocket.
 *
 * This one can drop, and pushes sent meanwhile are gone. The server keeps the connection subscribed
 * and a running turn running, so the page does what a reload does anyway: when the computer can be
 * reached again it loads again, under the same connection, and reads the chat from the source. There is
 * no replay buffer to keep in step with what the UI thinks it has seen. While the page waits, a request
 * fails at once instead of hanging on an answer that will never come.
 */
export class RemoteConnector implements Connector {
  private socket: WebSocket | null = null;
  private connected = false;
  private disposed = false;
  private everOpened = false;
  private retries = 0;
  private retryTimer: ReturnType<typeof setTimeout> | null = null;
  private checking = false;
  private ready: { promise: Promise<void>; resolve: () => void; reject: (error: Error) => void } | null = null;
  private messageHandlers = new Set<RawMessageHandler>();
  private connectionChangeHandlers = new Set<ConnectionChangeHandler>();
  private readonly createSocket: (url: string, protocols: string[]) => WebSocket;
  private readonly check: (token: string) => Promise<'ok' | 'refused' | 'unreachable'>;
  private readonly reload: () => void;

  constructor(options: RemoteConnectorOptions = {}) {
    this.createSocket = options.createSocket ?? ((url, protocols) => new WebSocket(url, protocols));
    this.check = options.check ?? checkRemoteToken;
    this.reload = options.reload ?? (() => window.location.reload());
  }

  get isConnected(): boolean {
    return this.connected;
  }

  connect(): Promise<void> {
    if (this.connected) return Promise.resolve();
    if (this.ready) return this.ready.promise;
    this.disposed = false;
    let resolve!: () => void;
    let reject!: (error: Error) => void;
    const promise = new Promise<void>((res, rej) => {
      resolve = res;
      reject = rej;
    });
    this.ready = { promise, resolve, reject };
    this.addRetryListeners();
    this.open();
    return promise;
  }

  private open(): void {
    const token = readRemoteToken();
    if (!token) {
      this.reload();
      return;
    }
    const scheme = window.location.protocol === 'https:' ? 'wss' : 'ws';
    const client = encodeURIComponent(remoteClientId());
    const socket = this.createSocket(`${scheme}://${window.location.host}/remote/ws?client=${client}`, [
      REMOTE_AUTH_SUBPROTOCOL,
      token,
    ]);
    this.socket = socket;
    socket.onopen = () => {
      if (socket !== this.socket) return;
      this.connected = true;
      this.everOpened = true;
      this.retries = 0;
      this.ready?.resolve();
      this.ready = null;
      this.notifyConnectionChange(true);
      this.send({ type: MessageType.CLIENT_INFO, payload: { userAgent: navigator.userAgent }, timestamp: Date.now() });
    };
    socket.onmessage = (event) => {
      if (socket === this.socket) this.dispatch(event.data);
    };
    socket.onclose = (event) => {
      if (socket === this.socket) this.closed(event.code);
    };
  }

  private closed(code: number): void {
    this.socket = null;
    const wasConnected = this.connected;
    this.connected = false;
    if (wasConnected) this.notifyConnectionChange(false);
    if (this.disposed) return;
    if (code === REMOTE_CLOSE_REVOKED) {
      clearRemoteToken();
      this.reload();
    } else if (code === REMOTE_CLOSE_TAKEN_OVER) {
      forgetRemoteClientId();
      this.reload();
    } else {
      this.scheduleRetry();
    }
  }

  private scheduleRetry(): void {
    if (this.retryTimer) return;
    const delay = Math.min(FIRST_RETRY_MS * 2 ** this.retries, LAST_RETRY_MS);
    this.retries++;
    this.retryTimer = setTimeout(() => {
      this.retryTimer = null;
      void this.retry();
    }, delay);
  }

  /**
   * A browser does not tell a page why a socket was refused, so ask. A removed device goes back to the
   * code. A page that has been connected loads again; one that never got that far tries once more.
   */
  private async retry(): Promise<void> {
    if (this.disposed || this.socket || this.checking) return;
    const token = readRemoteToken();
    if (!token) {
      this.reload();
      return;
    }
    this.checking = true;
    const answer = await this.check(token).finally(() => {
      this.checking = false;
    });
    if (this.disposed || this.socket) return;
    if (answer === 'refused') {
      clearRemoteToken();
      this.reload();
    } else if (answer === 'unreachable') {
      this.scheduleRetry();
    } else if (this.everOpened) {
      this.reload();
    } else {
      // The key is good and the socket still was not: the name may be another device's.
      forgetRemoteClientId();
      this.open();
    }
  }

  /** A phone that wakes or finds its network again does not wait out the backoff. */
  private retryNow = (): void => {
    if (document.visibilityState === 'hidden' || !this.retryTimer) return;
    clearTimeout(this.retryTimer);
    this.retryTimer = null;
    void this.retry();
  };

  private addRetryListeners(): void {
    window.addEventListener('online', this.retryNow);
    document.addEventListener('visibilitychange', this.retryNow);
  }

  disconnect(): void {
    this.disposed = true;
    if (this.retryTimer) clearTimeout(this.retryTimer);
    this.retryTimer = null;
    window.removeEventListener('online', this.retryNow);
    document.removeEventListener('visibilitychange', this.retryNow);
    this.ready?.reject(new Error('Remote connector disconnected'));
    this.ready = null;
    const socket = this.socket;
    this.socket = null;
    socket?.close();
    const wasConnected = this.connected;
    this.connected = false;
    if (wasConnected) this.notifyConnectionChange(false);
  }

  send(message: IPCMessage): void {
    if (!this.connected || !this.socket) throw new Error('Not connected to the computer');
    this.socket.send(JSON.stringify(message));
  }

  async ensureReady(): Promise<void> {
    if (this.connected) return;
    if (this.disposed) throw new Error('Remote connector disconnected');
    if (this.everOpened) throw new Error('Not connected to the computer');
    return this.connect();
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

  private dispatch(data: unknown): void {
    let message: unknown;
    try {
      message = JSON.parse(String(data));
    } catch (error) {
      console.error('[RemoteConnector] Error parsing message:', error);
      return;
    }
    if (typeof message !== 'object' || message === null || typeof (message as IPCMessage).type !== 'string') {
      console.error('[RemoteConnector] Ignoring a push that is not an IPC envelope');
      return;
    }
    const envelope = message as IPCMessage;
    if (envelope.type === MessageType.REMOTE_CONTENT_HIDDEN) {
      setRemoteContentHidden(true);
      return;
    }
    const refused = (envelope.payload as { refused?: unknown } | undefined)?.refused;
    if (envelope.type === MessageType.ERROR && typeof refused === 'string') {
      window.dispatchEvent(new CustomEvent(REMOTE_REFUSED_EVENT, { detail: { code: refused } }));
    }
    this.messageHandlers.forEach((handler) => {
      try {
        handler(envelope);
      } catch (error) {
        console.error('[RemoteConnector] Error in message handler:', error);
      }
    });
  }

  private notifyConnectionChange(connected: boolean): void {
    this.connectionChangeHandlers.forEach((handler) => {
      try {
        handler(connected);
      } catch (error) {
        console.error('[RemoteConnector] Error in connection change handler:', error);
      }
    });
  }
}
