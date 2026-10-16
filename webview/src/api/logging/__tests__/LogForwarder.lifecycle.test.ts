import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('../../bridge/authToken', () => ({
  ensureAuthTokenReady: () => Promise.resolve('test-token'),
  authSubprotocols: () => [],
  isRemoteBlocked: () => false,
}));

import { LogForwarder } from '../LogForwarder';

class Socket {
  static OPEN = 1;
  static instances: Socket[] = [];
  readyState = 0;
  onopen: (() => void) | null = null;
  onclose: (() => void) | null = null;
  onerror: (() => void) | null = null;
  send = vi.fn();
  close = vi.fn();
  constructor() { Socket.instances.push(this); }
  open() { this.readyState = Socket.OPEN; this.onopen?.(); }
}

let forwarder: LogForwarder;

beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal('WebSocket', Socket);
  Socket.instances = [];
  for (const method of ['log', 'info', 'warn', 'error', 'debug'] as const) {
    vi.spyOn(console, method).mockImplementation(() => {});
  }
  forwarder = new LogForwarder();
});

afterEach(() => {
  forwarder.dispose();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

describe('LogForwarder lifecycle', () => {
  it('starts once and releases a socket that has not connected yet', async () => {
    forwarder.start();
    forwarder.start();
    await Promise.resolve();
    expect(Socket.instances).toHaveLength(1);
    const socket = Socket.instances[0];
    forwarder.dispose();
    expect(socket.close).toHaveBeenCalledOnce();
    expect(socket.onopen).toBeNull();
    expect(socket.onclose).toBeNull();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('restores console methods and stops retaining later calls after disposal', () => {
    const original = console.log;
    forwarder.start();
    console.log('before');
    forwarder.dispose();
    expect(console.log).toBe(original);
    console.log('after');
    expect(forwarder.getHistoryCount()).toBe(1);
    expect(forwarder.getHistoryText()).not.toContain('after');
  });

  it('schedules a batch only when logs arrive and leaves no idle flush interval', async () => {
    forwarder.start();
    await Promise.resolve();
    const socket = Socket.instances[0];
    socket.open();
    expect(vi.getTimerCount()).toBe(0);
    console.log('one');
    console.log('two');
    expect(vi.getTimerCount()).toBe(1);
    vi.advanceTimersByTime(500);
    expect(socket.send).toHaveBeenCalledOnce();
    const payload = JSON.parse(socket.send.mock.calls[0][0]);
    expect(payload.entries.map((entry: { message: string }) => entry.message)).toEqual(['one', 'two']);
    expect(vi.getTimerCount()).toBe(0);
    vi.advanceTimersByTime(60_000);
    expect(socket.send).toHaveBeenCalledOnce();
  });

  it('bounds disconnected batches and flushes the newest entries after reconnecting', async () => {
    forwarder.start();
    await Promise.resolve();
    for (let i = 0; i < 600; i++) console.log(`line ${i}`);
    expect(vi.getTimerCount()).toBe(0);
    Socket.instances[0].open();
    const payload = JSON.parse(Socket.instances[0].send.mock.calls[0][0]);
    expect(payload.entries).toHaveLength(500);
    expect(payload.entries[0].message).toBe('line 100');
    expect(payload.entries[499].message).toBe('line 599');
  });
});
