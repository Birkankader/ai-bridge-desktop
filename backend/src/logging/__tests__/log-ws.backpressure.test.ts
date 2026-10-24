import { EventEmitter } from 'node:events';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { LogWebSocketServer } from '../log-ws';
import { ConnectionManager } from '../../ws/connection-manager';
import { MessageType } from '../../shared';
import type { WebSocket } from 'ws';

vi.mock('../../core/claude', () => ({
  Claude: { killTree: vi.fn(), killTreeNonBlocking: vi.fn(async () => {}) },
}));
vi.mock('../../core/features/runtime-tasks', () => ({
  runtimeTasks: () => ({ limiter: { shutdown: vi.fn(), cancelSession: vi.fn() } }),
}));

const transport = vi.hoisted(() => ({
  connect: undefined as ((socket: unknown) => void) | undefined,
  close: vi.fn(),
}));

vi.mock('ws', () => ({
  WebSocket: { OPEN: 1 },
  WebSocketServer: class {
    on(event: string, callback: (socket: unknown) => void) {
      if (event === 'connection') transport.connect = callback;
    }
    close = transport.close;
  },
}));

function socket(slow: boolean) {
  const callbacks: Array<(error?: Error) => void> = [];
  const ws = Object.assign(new EventEmitter(), {
    readyState: 1,
    bufferedAmount: 0,
    close: vi.fn((_code?: number, _reason?: string) => {}),
    send: vi.fn((_data: string, callback: (error?: Error) => void) => {
      if (slow) callbacks.push(callback);
      else callback();
    }),
  });
  ws.close.mockImplementation(() => { ws.readyState = 3; ws.emit('close'); });
  return { ws, callbacks };
}

describe('log WebSocket backpressure', () => {
  beforeEach(() => { vi.clearAllMocks(); });
  afterEach(() => { vi.restoreAllMocks(); });

  it('preserves log order for a slow client while a fast client receives immediately', async () => {
    const server = new LogWebSocketServer(vi.fn());
    const slow = socket(true);
    const fast = socket(false);
    transport.connect!(slow.ws);
    transport.connect!(fast.ws);
    try {
      const lines = ['first\n', 'Türkçe 🧪\n', 'last\n'];
      for (const line of lines) server.broadcast(line);
      expect(fast.ws.send).toHaveBeenCalledTimes(3);
      expect(slow.ws.send).toHaveBeenCalledTimes(1);
      for (let delivered = 1; delivered < 3; delivered++) {
        slow.callbacks.shift()!();
        const deadline = Date.now() + 2_000;
        while (slow.ws.send.mock.calls.length < delivered + 1) {
          if (Date.now() > deadline) throw new Error('Timed out waiting for asynchronous log delivery');
          await new Promise<void>(resolve => setTimeout(resolve, 1));
        }
        expect(slow.ws.send).toHaveBeenCalledTimes(delivered + 1);
      }
      slow.callbacks.shift()!();
      expect(slow.ws.send.mock.calls.map(([data]) => JSON.parse(data))).toEqual(
        lines.map(line => ({ type: MessageType.LOG_LINE, line })),
      );
      expect(slow.ws.send.mock.calls.map(([data]) => data)).toEqual(
        fast.ws.send.mock.calls.map(([data]) => data),
      );
    } finally {
      await server.close();
    }
  });

  it('removes a failed recipient before reporting and cancels pending delivery on client/server close', async () => {
    const server = new LogWebSocketServer(vi.fn());
    const failed = socket(true);
    const fast = socket(false);
    transport.connect!(failed.ws);
    transport.connect!(fast.ws);
    // Match Logger's console interception: reporting itself broadcasts a log.
    const report = vi.spyOn(console, 'error').mockImplementation(() => server.broadcast('delivery failed'));
    try {
      server.broadcast('first');
      server.broadcast('queued');
      failed.callbacks.shift()!(new Error('socket write failed'));
      expect(report).toHaveBeenCalledTimes(1);
      expect(failed.ws.close).toHaveBeenCalledWith(1011, 'Outbound log delivery failed');
      expect(failed.ws.send).toHaveBeenCalledTimes(1);
      expect(fast.ws.send.mock.calls.map(([data]) => JSON.parse(data).line)).toEqual([
        'first', 'queued', 'delivery failed',
      ]);

      const closing = socket(true);
      const shuttingDown = socket(true);
      transport.connect!(closing.ws);
      transport.connect!(shuttingDown.ws);
      server.broadcast('before close');
      server.broadcast('waiting at close');
      closing.callbacks.shift()!(); // Schedules a flush that close must cancel.
      closing.ws.close();
      await server.close();
      shuttingDown.callbacks.shift()!(); // Late socket completion cannot resurrect it.
      await new Promise<void>(resolve => setImmediate(resolve));
      server.broadcast('after server close');
      expect(closing.ws.send).toHaveBeenCalledTimes(1);
      expect(shuttingDown.ws.send).toHaveBeenCalledTimes(1);
      expect(transport.close).toHaveBeenCalledTimes(1);
    } finally {
      await server.close();
    }
  });

  it('closes only the saturated log subscriber with an explicit error while chat and fast logs continue', async () => {
    const server = new LogWebSocketServer(vi.fn());
    const manager = new ConnectionManager(true);
    const slowLog = socket(true);
    const fastLog = socket(false);
    const chat = socket(false);
    const chatId = manager.addConnection(chat.ws as unknown as WebSocket);
    transport.connect!(slowLog.ws);
    transport.connect!(fastLog.ws);
    const report = vi.spyOn(console, 'error').mockImplementation(() => server.broadcast('log delivery stopped'));
    try {
      await manager.sendTo(chatId, 'CHAT_REPLY', { message: 'before quota' });
      server.broadcast('first');
      // Non-awaitable console burst fills the 2 MiB admission budget before I/O yields.
      server.broadcast('x'.repeat(700_000));
      server.broadcast('y'.repeat(700_000));
      expect(report).toHaveBeenCalledOnce();
      expect(String(report.mock.calls[0][2])).toContain('quota exceeded');
      expect(slowLog.ws.close).toHaveBeenCalledWith(1011, 'Outbound log delivery failed');
      expect(slowLog.ws.send).toHaveBeenCalledTimes(1);
      server.broadcast('after quota');
      await manager.sendTo(chatId, 'CHAT_REPLY', { message: 'after quota' });
      expect(fastLog.ws.close).not.toHaveBeenCalled();
      expect(JSON.parse(fastLog.ws.send.mock.calls.at(-1)![0]).line).toBe('after quota');
      expect(chat.ws.close).not.toHaveBeenCalled();
      expect(chat.ws.send.mock.calls.map(([data]) => JSON.parse(data).payload.message)).toEqual([
        'before quota', 'after quota',
      ]);
    } finally {
      await server.close();
      await manager.shutdownAll();
    }
  });
});
