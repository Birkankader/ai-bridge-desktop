import { MessageType } from '@/shared';
import { authSubprotocols, ensureAuthTokenReady, isRemoteBlocked } from '../bridge/authToken';
import { stringifyBounded } from './stringifyBounded';

enum LogLevel {
  LOG = 'log',
  INFO = 'info',
  WARN = 'warn',
  ERROR = 'error',
  DEBUG = 'debug',
}

interface LogEntry {
  level: LogLevel;
  source: string;
  sessionId: string | null;
  message: string;
  timestamp: number;
}

const CONSOLE_METHODS = ['log', 'info', 'warn', 'error', 'debug'] as const;
const MAX_QUEUE_SIZE = 500;
/**
 * Investigation-only ring buffer (see `window.ccgLogs`). Not sent anywhere.
 *
 * Bounded by total size rather than by a line count. A line count is the wrong
 * unit for this: a busy turn writes a line per streamed token, so the 5000-line
 * cap this replaces held only ~84 seconds of one session — issue #232 came with
 * a log the reporter copied exactly as asked, and the entries that caused the
 * bug had already been pushed out of it before they could be read.
 *
 * The budget includes UTF-16 text and a per-entry metadata estimate, so even
 * empty log lines consume space. Keep the newest entry if it alone exceeds the
 * budget so an individual diagnostic payload is still available in full.
 */
const MAX_HISTORY_BYTES = 32 * 1024 * 1024;
/**
 * How much of one logged object (any argument that is not a string) is kept.
 * The console itself still gets the whole object; only the forwarded and
 * retained copy is cut. Serializing a whole transcript — what clicking a
 * message logs — froze the page; a single message, even with a large tool
 * result, fits.
 */
const MAX_ARG_CHARS = 256 * 1024;
const FLUSH_INTERVAL_MS = 500;
/**
 * First delay before reopening the `/logs` socket, doubling per failed attempt
 * up to {@link MAX_RECONNECT_DELAY_MS}. A backend that is down should not be
 * hammered twice a second forever, and the socket has nothing to say until it
 * is back, so a long gap costs nothing. The counter resets on every successful
 * connection, so a healthy backend that drops once is retried promptly again.
 */
const RECONNECT_DELAY_MS = 2000;
const MAX_RECONNECT_DELAY_MS = 30_000;

export class LogForwarder {
  private ws: WebSocket | null = null;
  private buffer: LogEntry[] = [];
  /** Full session history for investigation; drained only via window.ccgLogs. */
  private history: Array<LogEntry | undefined> = [];
  private historyHead = 0;
  /** Running estimate of retained history bytes, to trim without re-measuring. */
  private historyBytes: number = 0;
  private flushTimer: ReturnType<typeof setTimeout> | null = null;
  private reconnectTimer: ReturnType<typeof setTimeout> | null = null;
  /** Failed connection attempts since the last successful open; drives the backoff. */
  private reconnectAttempt = 0;
  private disposed: boolean = false;
  private started = false;
  private originalConsole: Record<string, (...args: unknown[]) => void> = {};
  private interceptedConsole: Record<string, (...args: unknown[]) => void> = {};
  private sessionId: string | null = null;

  start(): void {
    if (this.started || this.disposed) return;
    this.started = true;
    this.interceptConsole();
    this.exposeInvestigationApi();
    this.connect();
  }

  /**
   * The console history as one plain-text block, newest last. Used to hand over a
   * whole session's logs at once — from the command palette, or from the console
   * via `window.ccgLogs`.
   */
  getHistoryText(filter?: string): string {
    const entries = this.history.slice(this.historyHead).filter(
      (entry): entry is LogEntry => !!entry && (!filter || entry.message.includes(filter)),
    );
    return entries
      .map((e) => `${new Date(e.timestamp).toISOString()} [${e.level}] ${e.message}`)
      .join('\n');
  }

  getHistoryCount(): number {
    return this.history.length - this.historyHead;
  }

  clearHistory(): void {
    this.history = [];
    this.historyHead = 0;
    this.historyBytes = 0;
  }

  /**
   * Mirror the history helpers onto `window.ccgLogs` for use straight from the
   * browser console:
   *
   *   ccgLogs.copy()            all logs → clipboard
   *   ccgLogs.copy('[Bridge]')  only lines containing the filter
   *   ccgLogs.text()            same, returned as a string
   *   ccgLogs.clear()           reset the buffer
   */
  private exposeInvestigationApi(): void {
    (window as unknown as { ccgLogs: unknown }).ccgLogs = {
      text: (filter?: string) => this.getHistoryText(filter),
      count: () => this.getHistoryCount(),
      clear: () => {
        this.clearHistory();
        return 'cleared';
      },
      copy: async (filter?: string) => {
        const text = this.getHistoryText(filter);
        try {
          await navigator.clipboard.writeText(text);
          return `copied ${text.split('\n').length} lines`;
        } catch {
          // Clipboard needs a focused document; fall back to a manual selection.
          return text;
        }
      },
    };
  }

  dispose(): void {
    this.disposed = true;
    if (this.flushTimer) {
      clearTimeout(this.flushTimer);
      this.flushTimer = null;
    }
    if (this.reconnectTimer) {
      clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
    }
    if (this.ws) {
      this.ws.onopen = null;
      this.ws.onclose = null;
      this.ws.onerror = null;
      this.ws.close();
      this.ws = null;
    }
    for (const method of CONSOLE_METHODS) {
      if (console[method] === this.interceptedConsole[method]) {
        console[method] = this.originalConsole[method];
      }
    }
    this.buffer = [];
  }

  setSessionId(sessionId: string | null): void {
    this.sessionId = sessionId;
  }

  /**
   * Reopen the socket after a failure, waiting longer after each consecutive
   * one. `reconnectAttempt` is reset by {@link connect}'s `onopen`, so a socket
   * that ever succeeds starts over at the shortest delay.
   */
  private scheduleReconnect(): void {
    if (this.reconnectTimer) clearTimeout(this.reconnectTimer);
    const delay = Math.min(RECONNECT_DELAY_MS * 2 ** this.reconnectAttempt, MAX_RECONNECT_DELAY_MS);
    this.reconnectAttempt++;
    this.reconnectTimer = setTimeout(() => {
      this.reconnectTimer = null;
      this.connect();
    }, delay);
  }

  private connect(): void {
    // Never open a doomed/forbidden logs socket (unpaired remote device). Logging
    // is best-effort — silently stay disconnected.
    if (this.disposed || isRemoteBlocked()) return;

    const protocol = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
    const wsUrl = `${protocol}//${window.location.host}/logs`;

    // The /logs control channel requires the same per-launch auth token, carried
    // as the `ai-bridge-auth` subprotocol. The token may only be available after the
    // async pairing exchange, so resolve it first — and never construct a socket
    // with an empty token ('' subprotocol is invalid and throws).
    void ensureAuthTokenReady().then((token) => {
      if (this.disposed || isRemoteBlocked()) return;
      if (!token) {
        // No token yet (pairing pending/failed) — retry later, best-effort.
        this.scheduleReconnect();
        return;
      }
      const ws = new WebSocket(wsUrl, authSubprotocols());
      // Retain connecting sockets too, so unmount can close them before open.
      this.ws = ws;
      ws.onopen = () => {
        this.reconnectAttempt = 0;
        this.flush();
      };
      ws.onclose = () => {
        this.ws = null;
        if (!this.disposed && !isRemoteBlocked()) {
          this.scheduleReconnect();
        }
      };
      ws.onerror = () => {
        // onclose is called automatically
      };
    });
  }

  private interceptConsole(): void {
    for (const method of CONSOLE_METHODS) {
      const original = console[method];
      this.originalConsole[method] = original;

      const intercept = (...args: unknown[]) => {
        original.apply(console, args);
        if (this.disposed) return;

        const message = args
          .map((a) => {
            if (typeof a === 'string') return a;
            try {
              return stringifyBounded(a, MAX_ARG_CHARS);
            } catch {
              return String(a);
            }
          })
          .join(' ');
        const entry: LogEntry = {
          level: method as unknown as LogLevel,
          source: 'webview',
          sessionId: this.sessionId,
          message,
          timestamp: Date.now(),
        };
        this.buffer.push(entry);

        if (this.buffer.length > MAX_QUEUE_SIZE) {
          this.buffer = this.buffer.slice(-MAX_QUEUE_SIZE);
        }

        this.history.push(entry);
        this.historyBytes += this.entryBytes(entry);
        // Advancing an index is O(1); Array.shift moves every retained entry.
        // Clear evicted slots immediately, then occasionally compact the slots.
        while (this.historyBytes > MAX_HISTORY_BYTES && this.getHistoryCount() > 1) {
          const dropped = this.history[this.historyHead];
          this.history[this.historyHead++] = undefined;
          if (dropped) this.historyBytes -= this.entryBytes(dropped);
        }
        if (this.historyHead >= 1024 && this.historyHead * 2 >= this.history.length) {
          this.history = this.history.slice(this.historyHead);
          this.historyHead = 0;
        }
        this.scheduleFlush();
      };
      this.interceptedConsole[method] = intercept;
      console[method] = intercept;
    }
  }

  private entryBytes(entry: LogEntry): number {
    // UTF-16 text plus conservative per-entry metadata. Empty console calls
    // must consume budget too, or an idle log spammer can grow it indefinitely.
    return entry.message.length * 2 + 128;
  }

  private scheduleFlush(): void {
    if (this.flushTimer !== null || !this.ws || this.ws.readyState !== WebSocket.OPEN) return;
    this.flushTimer = setTimeout(() => {
      this.flushTimer = null;
      this.flush();
    }, FLUSH_INTERVAL_MS);
  }

  private flush(): void {
    if (this.buffer.length === 0) return;
    if (!this.ws || this.ws.readyState !== WebSocket.OPEN) return;

    const entries = this.buffer.splice(0);
    this.ws.send(JSON.stringify({ type: MessageType.LOG_BATCH, entries }));
  }
}

let logForwarder: LogForwarder;

export function initLogForwarder(): LogForwarder {
  logForwarder?.dispose();
  logForwarder = new LogForwarder();
  logForwarder.start();
  return logForwarder;
}

export function getLogForwarder(): LogForwarder {
  return logForwarder;
}
