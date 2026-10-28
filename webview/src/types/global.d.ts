/**
 * Global type definitions for the webview <-> Rust host IPC
 */

interface Window {
  /**
   * Tauri runtime marker.
   * Injected by Tauri into every page it hosts before the page's JS runs; the value is Tauri's own
   * (IPC callback plumbing and window metadata), so the webview only tests for its presence.
   */
  __TAURI_INTERNALS__?: unknown;
}

/**
 * IPC message envelope between the WebView and the Rust host
 */
interface IPCMessage {
  /** Session owning a pushed event; CLI payloads remain unchanged. */
  sessionId?: string;
  /**
   * Message type identifier
   * One of the `MessageType` values (`@/shared/message-type.ts`).
   */
  type: string;

  /**
   * Unique request identifier for matching responses
   */
  requestId?: string;

  /**
   * Message payload (type-specific data)
   */
  payload?: Record<string, unknown>;

  /**
   * Unix timestamp in milliseconds
   */
  timestamp: number;
}

/**
 * Typed payload interfaces for specific IPC message types.
 * IPCMessage.payload is Record<string, unknown> for flexibility,
 * but these interfaces document the expected shape for each message type.
 */

/** Payload for SEND_MESSAGE (WebView -> host) */
interface SendMessagePayload {
  sessionId: string;
  content: string;
  /** Image attachments encoded as base64 inline data */
  attachments?: Array<{
    fileName: string;
    mimeType: string;
    base64: string;
  }>;
  context: Array<Record<string, unknown>>;
  workingDir: string;
  inputMode: string;
  /** User-selected model, used to spawn the CLI with `--model`. */
  model?: string;
}

// NOTE: The legacy `MessageTypes` ambient constant was removed. The single
// source of truth for IPC message types is the `MessageType` enum in
// `@/shared` (src/shared/message-type.ts).
