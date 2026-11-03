// webview/src/api/bridge/TauriConnector.ts

import { invoke } from '@tauri-apps/api/core';
import type { UnlistenFn } from '@tauri-apps/api/event';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
import type { Connector, RawMessageHandler, ConnectionChangeHandler } from './Connector';
import { MessageType } from '@/shared';

/** The Tauri command every message from the UI goes through (`desktop/src-tauri`, `ipc_message`). */
export const TAURI_IPC_COMMAND = 'ipc_message';
/** The Tauri event every message from the host comes back on: responses and pushes alike. */
export const TAURI_PUSH_EVENT = 'ipc-push';

/**
 * The transport of AI Bridge: Tauri IPC to the Rust host. The envelope (`IPCMessage`) carries a
 * `type`, a `requestId` and a `payload`; Bridge matches a response to its request by `requestId` and
 * hands every other message to the per-type subscriptions.
 *
 * - UI to host: `invoke('ipc_message', { message })`. The command answers nothing useful; the answer
 *   to a request comes back as an event, matched by `requestId`.
 * - Host to UI: the `ipc-push` event, listened to on the current webview window, so a push meant for
 *   one window (`emit_to`) reaches only that window and a broadcast reaches all of them.
 *
 * There is nothing to drop, so here there is no token, no pairing and no reconnect loop (a paired device
 * has them, in RemoteConnector). The window label
 * plays the role of `panelId` (see resolvePanelId), and the host reads it from the window the command
 * came from, so nothing about the window is sent here.
 */
export class TauriConnector implements Connector {
  private connected = false;
  private disposed = false;
  private connecting: Promise<void> | null = null;
  private unlisten: UnlistenFn | null = null;
  /** Bumped by connect() and disconnect(); a listener registration from an older one is discarded. */
  private generation = 0;
  private messageHandlers = new Set<RawMessageHandler>();
  private connectionChangeHandlers = new Set<ConnectionChangeHandler>();

  get isConnected(): boolean {
    return this.connected;
  }

  /**
   * Register the `ipc-push` listener, then tell the host who is on the other end (CLIENT_INFO) and
   * resolve. Several calls share one attempt.
   */
  connect(): Promise<void> {
    if (this.connected) return Promise.resolve();
    if (this.connecting) return this.connecting;
    this.disposed = false;
    const generation = ++this.generation;
    const attempt = this.open(generation).finally(() => {
      if (this.connecting === attempt) this.connecting = null;
    });
    this.connecting = attempt;
    return attempt;
  }

  private async open(generation: number): Promise<void> {
    const unlisten = await getCurrentWebviewWindow().listen<unknown>(TAURI_PUSH_EVENT, (event) => {
      this.dispatch(event.payload);
    });
    if (this.disposed || generation !== this.generation) {
      // disconnect() ran while the registration was in flight: it must not outlive the connector.
      unlisten();
      throw new Error('Tauri connector disconnected');
    }
    this.unlisten = unlisten;
    this.connected = true;
    this.notifyConnectionChange(true);
    // Tell the host the webview UA for the "Web View" line in About. Informational only.
    try {
      this.send({ type: MessageType.CLIENT_INFO, payload: { userAgent: navigator.userAgent }, timestamp: Date.now() });
    } catch {
      // Ignore send failures — the About line is informational only.
    }
  }

  disconnect(): void {
    this.disposed = true;
    this.generation++;
    this.connecting = null;
    const unlisten = this.unlisten;
    this.unlisten = null;
    try {
      unlisten?.();
    } catch (error) {
      console.error('[TauriConnector] Error removing the ipc-push listener:', error);
    }
    const wasConnected = this.connected;
    this.connected = false;
    if (wasConnected) this.notifyConnectionChange(false);
  }

  /**
   * Fire-and-forget: the command's own result carries nothing. A command that fails (the host rejected the
   * call, or Tauri could not reach it) never produces a response event, so for a request it is turned into
   * the ERROR the host would have sent, and the caller sees the reason instead of a 30 s timeout.
   */
  send(message: IPCMessage): void {
    if (!this.connected) throw new Error('Tauri IPC is not connected');
    invoke(TAURI_IPC_COMMAND, { message }).catch((error: unknown) => {
      const reason = error instanceof Error ? error.message : String(error);
      if (message.requestId) {
        this.dispatch({
          type: MessageType.ERROR,
          requestId: message.requestId,
          payload: { error: reason },
          timestamp: Date.now(),
        });
      } else {
        console.warn('[TauriConnector] IPC command failed:', message.type, reason);
      }
    });
  }

  /** Resolves once connected, starting the connection when nothing has yet. Rejects after disconnect(). */
  async ensureReady(): Promise<void> {
    if (this.connected) return;
    if (this.connecting) return this.connecting;
    if (this.disposed) throw new Error('Tauri connector disconnected');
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

  /** Hand one event payload to the handlers. The host emits the envelope object; a JSON string is accepted too. */
  private dispatch(payload: unknown): void {
    let message: unknown = payload;
    if (typeof message === 'string') {
      try {
        message = JSON.parse(message);
      } catch (error) {
        console.error('[TauriConnector] Error parsing message:', error);
        return;
      }
    }
    if (!isEnvelope(message)) {
      console.error('[TauriConnector] Ignoring a push that is not an IPC envelope');
      return;
    }
    this.messageHandlers.forEach(handler => {
      try {
        handler(message);
      } catch (error) {
        console.error('[TauriConnector] Error in message handler:', error);
      }
    });
  }

  private notifyConnectionChange(connected: boolean): void {
    this.connectionChangeHandlers.forEach(handler => {
      try {
        handler(connected);
      } catch (error) {
        console.error('[TauriConnector] Error in connection change handler:', error);
      }
    });
  }
}

function isEnvelope(value: unknown): value is IPCMessage {
  return typeof value === 'object' && value !== null && typeof (value as { type?: unknown }).type === 'string';
}
