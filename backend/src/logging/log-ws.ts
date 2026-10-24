import { WebSocketServer, WebSocket } from 'ws';
import type { IncomingMessage } from 'http';
import type { Duplex } from 'stream';
import { MessageType } from '../shared';
import { BudgetedWebSocketSender } from '../ws/budgeted-sender';

export enum LogLevel {
  LOG = 'log',
  INFO = 'info',
  WARN = 'warn',
  ERROR = 'error',
  DEBUG = 'debug',
}

export interface LogEntry {
  level: LogLevel;
  source: string;
  sessionId: string | null;
  message: string;
  timestamp: number;
}

interface LogBatchMessage {
  type: MessageType.LOG_BATCH;
  entries: LogEntry[];
}

export class LogWebSocketServer {
  private readonly wss: WebSocketServer;
  private readonly clients: Set<WebSocket> = new Set();
  private readonly senders = new Map<WebSocket, BudgetedWebSocketSender>();
  private readonly cleanups = new Set<Promise<void>>();
  private closing: Promise<void> | undefined;
  private readonly onLogBatch: (entries: LogEntry[]) => void;

  constructor(onLogBatch: (entries: LogEntry[]) => void) {
    this.onLogBatch = onLogBatch;
    this.wss = new WebSocketServer({ noServer: true });

    this.wss.on('connection', (ws: WebSocket) => {
      this.clients.add(ws);
      this.senders.set(ws, new BudgetedWebSocketSender(ws, {
        // console.* cannot await admission. Never move log overflow into an
        // unbounded Promise queue or block chat on a diagnostic subscriber.
        overflow: 'close',
        onError: error => {
          // Console output is broadcast back through this server. Remove the
          // failing recipient first so reporting an error cannot feed its queue.
          this.removeClient(ws);
          console.error('[node-backend]', 'Log WebSocket delivery failed:', error);
          try { ws.close(1011, 'Outbound log delivery failed'); } catch { /* Already closed. */ }
        },
      }));

      ws.on('message', (data: Buffer) => {
        let parsed: LogBatchMessage;
        try {
          parsed = JSON.parse(data.toString()) as LogBatchMessage;
        } catch {
          return;
        }

        if (parsed.type === MessageType.LOG_BATCH) {
          this.onLogBatch(parsed.entries);
        }
      });

      ws.on('close', () => {
        this.removeClient(ws);
      });
    });
  }

  handleUpgrade(request: IncomingMessage, socket: Duplex, head: Buffer): void {
    this.wss.handleUpgrade(request, socket, head, (ws) => {
      this.wss.emit('connection', ws, request);
    });
  }

  broadcast(line: string): void {
    const payload = JSON.stringify({ type: MessageType.LOG_LINE, line });
    for (const sender of this.senders.values()) sender.send(payload);
  }

  private removeClient(ws: WebSocket): void {
    this.clients.delete(ws);
    const sender = this.senders.get(ws);
    this.senders.delete(ws);
    if (sender) {
      const cleanup = sender.dispose();
      this.cleanups.add(cleanup);
      void cleanup.finally(() => this.cleanups.delete(cleanup));
    }
  }

  close(): Promise<void> {
    if (this.closing) return this.closing;
    for (const ws of this.clients) {
      this.removeClient(ws);
      ws.close();
    }
    this.wss.close();
    this.closing = Promise.all(this.cleanups).then(() => {});
    return this.closing;
  }
}
