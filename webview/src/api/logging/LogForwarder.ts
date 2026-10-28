import { MessageType } from '@/shared';
import { getBridge } from '../bridge/Bridge';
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
 * After the IPC transport reports that it could not deliver a batch, the next batch waits
 * twice as long as the one before (starting at twice {@link FLUSH_INTERVAL_MS}), up to this.
 */
const MAX_FLUSH_BACKOFF_MS = 30_000;
/** What the Bridge and the Tauri connector put first when they warn about a message that was not sent. */
const TRANSPORT_WARNING_TAGS = ['[Bridge]', '[TauriConnector]'];

/**
 * Whether a console call is the transport saying that it could not deliver one of our own
 * `LOG_BATCH` messages (`[Bridge] sendRaw failed: LOG_BATCH ...`, `[TauriConnector] IPC command
 * failed: LOG_BATCH ...`). Forwarding such a line would make the failure produce the log line that
 * is the next batch that fails.
 */
function isLogBatchTransportFailure(args: unknown[]): boolean {
  const first = args[0];
  if (typeof first !== 'string' || !TRANSPORT_WARNING_TAGS.some((tag) => first.startsWith(tag))) return false;
  return args.some((arg) => typeof arg === 'string' && arg.includes(MessageType.LOG_BATCH));
}

/**
 * Forwards the console to the host's log files: each batch is sent as a LOG_BATCH message through the
 * Bridge (Tauri IPC), with the entries in `payload`.
 */
export class LogForwarder {
  /** Stops listening for the IPC connection to come up. */
  private unsubscribeConnection: (() => void) | null = null;
  /** True while a batch is being handed to the Bridge (see {@link flushOverIpc}). */
  private flushing = false;
  /**
   * The transport reported a failed batch since the last one was handed over. The
   * report arrives after `invoke` rejects, i.e. after {@link flushing} is long cleared.
   */
  private failedSinceLastSend = false;
  /** Consecutive batches the transport failed to deliver; drives the backoff. */
  private failureStreak = 0;
  /** No batch leaves before this time (`Date.now()`), set after a failed batch. */
  private retryAt = 0;
  private buffer: LogEntry[] = [];
  /** Full session history for investigation; drained only via window.ccgLogs. */
  private history: Array<LogEntry | undefined> = [];
  private historyHead = 0;
  /** Running estimate of retained history bytes, to trim without re-measuring. */
  private historyBytes: number = 0;
  private flushTimer: ReturnType<typeof setTimeout> | null = null;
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
    this.connectOverIpc();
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
    this.unsubscribeConnection?.();
    this.unsubscribeConnection = null;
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

  private connectOverIpc(): void {
    if (this.disposed) return;
    const bridge = getBridge();
    this.unsubscribeConnection = bridge.onConnectionChange((connected) => {
      if (connected) this.flush();
    });
    if (bridge.isConnected) this.flush();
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
        // The transport telling us a batch of ours failed is news to the backoff, not a log line to
        // send: queueing it would answer every failure with another batch to fail. It is still in the
        // console and in the investigation history.
        const transportFailure = isLogBatchTransportFailure(args);
        if (transportFailure) {
          this.noteBatchFailure();
        } else {
          this.buffer.push(entry);
          if (this.buffer.length > MAX_QUEUE_SIZE) {
            this.buffer = this.buffer.slice(-MAX_QUEUE_SIZE);
          }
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
        // A line logged while a batch is being handed over (the Bridge warning about a failed send) waits
        // for the next flush that something else triggers; scheduling one here would make a send that
        // keeps failing log, flush and fail again every interval. The asynchronous report of a failed
        // send gets no flush of its own either (see above).
        if (!this.flushing && !transportFailure) this.scheduleFlush();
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
    if (this.flushTimer !== null || !this.canSend()) return;
    // After a failed batch the wait is the backoff, not the usual interval.
    const delay = Math.max(FLUSH_INTERVAL_MS, this.retryAt - Date.now());
    this.flushTimer = setTimeout(() => {
      this.flushTimer = null;
      this.flush();
    }, delay);
  }

  /**
   * The transport could not deliver the last batch. That batch is gone (logging is best-effort), and
   * the next one waits {@link MAX_FLUSH_BACKOFF_MS}-capped, doubling per consecutive failure, so a
   * broken IPC is tried a handful of times a minute instead of twice a second.
   */
  private noteBatchFailure(): void {
    this.failedSinceLastSend = true;
    this.failureStreak++;
    const delay = Math.min(FLUSH_INTERVAL_MS * 2 ** this.failureStreak, MAX_FLUSH_BACKOFF_MS);
    this.retryAt = Date.now() + delay;
  }

  /** Whether a batch can leave right now: the IPC connection is up. */
  private canSend(): boolean {
    return getBridge().isConnected;
  }

  private flush(): void {
    if (this.buffer.length === 0) return;
    if (!this.canSend()) return;
    // Still backing off after a failed batch: what is logged meanwhile waits in the buffer.
    if (Date.now() < this.retryAt) {
      this.scheduleFlush();
      return;
    }

    this.flushOverIpc(this.buffer.splice(0));
  }

  /**
   * One batch as a fire-and-forget LOG_BATCH message, with the entries under `payload`. A batch the
   * Bridge refuses, or that `invoke` later rejects, is dropped: logging is best-effort and must never
   * feed itself, and the failure it reports is recognised in the console hook and answered with a
   * backoff.
   */
  private flushOverIpc(entries: LogEntry[]): void {
    // The previous batch went unreported (a failure would have arrived long before this flush), so
    // the transport works again: start the backoff over.
    if (!this.failedSinceLastSend) this.failureStreak = 0;
    this.failedSinceLastSend = false;
    this.flushing = true;
    try {
      getBridge().sendRaw({ type: MessageType.LOG_BATCH, payload: { entries }, timestamp: Date.now() });
    } finally {
      this.flushing = false;
    }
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
