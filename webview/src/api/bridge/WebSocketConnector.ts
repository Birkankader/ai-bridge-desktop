// webview/src/api/bridge/WebSocketConnector.ts

import type { Connector, RawMessageHandler, ConnectionChangeHandler } from './Connector';
import { detectRuntime } from '../../config/environment';
import {
  authSubprotocols,
  ensureAuthTokenReady,
  hasPairCode,
  getPairingStatus,
  persistValidatedToken,
  isRemoteBlocked,
} from './authToken';
import { resolvePanelId } from './resolvePanelId';
import { MessageType } from '@/shared';
import { markStartup } from '@/performance/startupDiagnostics';

export class WebSocketConnector implements Connector {
  private ws: WebSocket | null = null;
  private connected = false;
  private isConnecting = false;
  private reconnectTimeout: ReturnType<typeof setTimeout> | null = null;
  private messageHandlers = new Set<RawMessageHandler>();
  private connectionChangeHandlers = new Set<ConnectionChangeHandler>();
  private disposed = false;
  private connectionGeneration = 0;
  private pendingConnectReject: ((error: Error) => void) | null = null;
  private readinessWaiters = new Set<{
    resolve: () => void;
    reject: (error: Error) => void;
    timeoutId: ReturnType<typeof setTimeout>;
  }>();

  get isConnected(): boolean {
    return this.connected;
  }

  async connect(): Promise<void> {
    if (this.connected) return;
    if (this.isConnecting) return this.waitForConnection();
    this.disposed = false;

    return new Promise<void>((resolve, reject) => {
      this.pendingConnectReject = reject;
      this.connectInternal(() => {
        if (this.pendingConnectReject === reject) this.pendingConnectReject = null;
        resolve();
      }, (error) => {
        if (this.pendingConnectReject === reject) this.pendingConnectReject = null;
        reject(error);
      });
    });
  }

  private connectInternal(
    onFirstConnect?: (value: void) => void,
    onFirstError?: (reason: Error) => void
  ): void {
    if (this.isConnecting || this.disposed) return;
    this.isConnecting = true;
    const generation = ++this.connectionGeneration;
    if (this.reconnectTimeout !== null) {
      clearTimeout(this.reconnectTimeout);
      this.reconnectTimeout = null;
    }
    this.closeSocket();

    // Token acquisition may be ASYNC on the pairing path: a `?pair=` code (the
    // sole production delivery, for both local and remote clients) must be
    // exchanged for the real token at POST /pair before we can open the control
    // channel. Await it so no socket is ever opened token-less. When a validated
    // token is already cached (sessionStorage) or in dev, this resolves
    // synchronously-fast.
    ensureAuthTokenReady()
      .then((token) => {
        // A previous page/connection may finish pairing after a new one starts.
        // Its result cannot create a socket or reset the new attempt's state.
        if (this.disposed || generation !== this.connectionGeneration) return;
        // Remote pairing failed (code expired/locked/unreachable): don't open a
        // doomed socket and don't spin a silent 401 reconnect loop — the UI
        // surfaces a "rescan the QR" state driven by the pairing status.
        if (!token && hasPairCode() && getPairingStatus().state === 'failed') {
          this.isConnecting = false;
          onFirstError?.(new Error('Remote pairing failed'));
          onFirstError = undefined;
          onFirstConnect = undefined;
          return;
        }
        // Unpaired remote device (tunnel URL, no ?pair= code, no stored token):
        // definitively forbidden. Don't hammer /ws with 401s — the ForbiddenNotice
        // shows a hard "403" block instead.
        if (!token && isRemoteBlocked()) {
          this.isConnecting = false;
          onFirstError?.(new Error('Forbidden: unpaired remote device'));
          onFirstError = undefined;
          onFirstConnect = undefined;
          return;
        }
        this.openSocket(generation, onFirstConnect, onFirstError);
      })
      .catch(() => {
        if (this.disposed || generation !== this.connectionGeneration) return;
        // ensureAuthTokenReady never rejects, but guard defensively.
        this.isConnecting = false;
        onFirstError?.(new Error('WebSocket authentication failed'));
        onFirstError = undefined;
        onFirstConnect = undefined;
        this.scheduleReconnect();
      });
  }

  private openSocket(
    generation: number,
    onFirstConnect?: (value: void) => void,
    onFirstError?: (reason: Error) => void
  ): void {
    const protocol = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
    const env = detectRuntime();
    // panelId identifies this webview's panel so the backend can route
    // panel-scoped events (e.g. NATIVE_DROP, editor-context) back to the exact
    // webview. In JCEF it comes from the URL (`?panelId=UUID`, embedded by
    // ClaudeCodePanel); in the browser resolvePanelId mints a stable per-tab id.
    const panelId = resolvePanelId();
    const panelParam = panelId ? `&panelId=${encodeURIComponent(panelId)}` : '';
    const wsUrl = `${protocol}//${window.location.host}/ws?env=${env}${panelParam}`;
    console.log('[WebSocketConnector] Connecting to:', wsUrl);

    // Carry the per-launch auth token as the `ai-bridge-auth` subprotocol so the
    // backend's upgrade handler accepts the control channel (Phase 1 requires it).
    const ws = new WebSocket(wsUrl, authSubprotocols());
    this.ws = ws;
    const isCurrent = () => !this.disposed && generation === this.connectionGeneration && this.ws === ws;

    ws.onopen = () => {
      if (!isCurrent()) return;
      console.log('[WebSocketConnector] Connected');
      this.isConnecting = false;
      this.connected = true;
      markStartup('websocket-connected');
      // The handshake passed the backend's token gate, so this token is valid —
      // persist it (validate-then-store) so a page reload reconnects without
      // re-redeeming a pairing code (the ?pair= code is single-use / already
      // consumed). A wrong token never reaches here.
      persistValidatedToken();
      this.notifyConnectionChange(true);
      // Tell the backend the browser UA so telemetry can identify the client (meaningful in standalone mode).
      // Harmless in JetBrains mode, where the AI_BRIDGE_CLIENT_INFO env takes precedence.
      try {
        ws.send(JSON.stringify({ type: MessageType.CLIENT_INFO, payload: { userAgent: navigator.userAgent } }));
      } catch {
        // Ignore send failures — telemetry never affects app behavior.
      }
      onFirstConnect?.();
      // Set to undefined after the first connection so later reconnects don't call it
      onFirstConnect = undefined;
      onFirstError = undefined;
    };

    ws.onmessage = (event) => {
      if (!isCurrent()) return;
      try {
        const message: IPCMessage = JSON.parse(event.data);
        this.messageHandlers.forEach(handler => {
          try {
            handler(message);
          } catch (error) {
            console.error('[WebSocketConnector] Error in message handler:', error);
          }
        });
      } catch (error) {
        console.error('[WebSocketConnector] Error parsing message:', error);
      }
    };

    ws.onclose = () => {
      if (!isCurrent()) return;
      console.log('[WebSocketConnector] Disconnected');
      this.isConnecting = false;
      this.ws = null;
      this.connected = false;
      this.notifyConnectionChange(false);
      onFirstError?.(new Error('WebSocket disconnected'));
      onFirstError = undefined;
      onFirstConnect = undefined;

      // Auto-reconnect (only if not disposed)
      this.scheduleReconnect();
    };

    ws.onerror = (error) => {
      if (!isCurrent()) return;
      console.error('[WebSocketConnector] Error:', error);
      this.isConnecting = false;
      if (onFirstError) {
        onFirstError(new Error('WebSocket connection error'));
        onFirstError = undefined;
        onFirstConnect = undefined;
      }
    };
  }

  /**
   * Schedule a delayed reconnect unless disposed or the remote pairing failed
   * unrecoverably (an expired/locked code can only be fixed by rescanning the
   * QR, i.e. a fresh page load — retrying token-less would just 401-loop).
   */
  private scheduleReconnect(): void {
    if (this.disposed || this.reconnectTimeout !== null) return;
    if (hasPairCode() && getPairingStatus().state === 'failed') {
      console.log('[WebSocketConnector] Remote pairing failed — not reconnecting; rescan the QR.');
      return;
    }
    if (isRemoteBlocked()) {
      console.log('[WebSocketConnector] Unpaired remote device — not reconnecting (403).');
      return;
    }
    this.reconnectTimeout = setTimeout(() => {
      this.reconnectTimeout = null;
      console.log('[WebSocketConnector] Attempting to reconnect...');
      this.connectInternal();
    }, 2000);
  }

  disconnect(): void {
    this.disposed = true;
    this.connectionGeneration++;
    const error = new Error('WebSocket disconnected');
    this.pendingConnectReject?.(error);
    this.pendingConnectReject = null;
    this.settleReadinessWaiters(error);

    if (this.reconnectTimeout !== null) {
      clearTimeout(this.reconnectTimeout);
      this.reconnectTimeout = null;
    }

    this.closeSocket();

    this.isConnecting = false;
    this.connected = false;
    this.notifyConnectionChange(false);
  }

  private closeSocket(): void {
    const socket = this.ws;
    this.ws = null;
    if (!socket) return;
    socket.onopen = null;
    socket.onclose = null;
    socket.onmessage = null;
    socket.onerror = null;
    socket.close();
  }

  private settleReadinessWaiters(error?: Error): void {
    for (const waiter of this.readinessWaiters) {
      clearTimeout(waiter.timeoutId);
      if (error) waiter.reject(error);
      else waiter.resolve();
    }
    this.readinessWaiters.clear();
  }

  send(message: IPCMessage): void {
    if (!this.ws || this.ws.readyState !== WebSocket.OPEN) {
      throw new Error('WebSocket is not connected');
    }
    this.ws.send(JSON.stringify(message));
  }

  /**
   * Wait for the WebSocket OPEN state (resolves immediately if already connected).
   * Used in DEV mode to wait for the connection before sending.
   */
  waitForConnection(timeout = 5000): Promise<void> {
    if (this.disposed) return Promise.reject(new Error('WebSocket disconnected'));
    if (this.ws?.readyState === WebSocket.OPEN) return Promise.resolve();

    // Resolve from onopen instead of polling every 50ms for every pending RPC.
    // Explicit disconnect rejects all waiters and clears their deadlines.
    return new Promise((resolve, reject) => {
      const timeoutId = setTimeout(() => {
        this.readinessWaiters.delete(waiter);
        reject(new Error('WebSocket connection timeout'));
      }, timeout);
      const waiter = { resolve, reject, timeoutId };
      this.readinessWaiters.add(waiter);
    });
  }

  /**
   * ensureReady: wait for the connection. Delegates to waitForConnection().
   * Implements the Connector interface.
   */
  async ensureReady(): Promise<void> {
    if (this.connected && this.ws?.readyState === WebSocket.OPEN) return;
    await this.waitForConnection();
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

  private notifyConnectionChange(connected: boolean): void {
    if (connected) this.settleReadinessWaiters();
    this.connectionChangeHandlers.forEach(handler => {
      try {
        handler(connected);
      } catch (error) {
        console.error('[WebSocketConnector] Error in connection change handler:', error);
      }
    });
  }
}
