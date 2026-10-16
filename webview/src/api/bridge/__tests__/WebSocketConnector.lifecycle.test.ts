import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const auth = vi.hoisted(() => ({ ready: vi.fn() }));
vi.mock('../authToken', () => ({
  ensureAuthTokenReady: auth.ready,
  authSubprotocols: () => [], hasPairCode: () => false,
  getPairingStatus: () => ({ state: 'idle' }), persistValidatedToken: vi.fn(), isRemoteBlocked: () => false,
}));
vi.mock('../../../config/environment', () => ({ detectRuntime: () => 'jetbrains' }));
vi.mock('../resolvePanelId', () => ({ resolvePanelId: () => 'lifecycle-panel' }));

import { WebSocketConnector } from '../WebSocketConnector';

class Socket {
  static OPEN = 1;
  static instances: Socket[] = [];
  readyState = 0;
  onopen: (() => void) | null = null;
  onclose: (() => void) | null = null;
  onerror: ((error: unknown) => void) | null = null;
  onmessage: ((event: { data: string }) => void) | null = null;
  send = vi.fn();
  close = vi.fn();
  constructor() { Socket.instances.push(this); }
  open() { this.readyState = Socket.OPEN; this.onopen?.(); }
  remoteClose() { this.readyState = 3; this.onclose?.(); }
}

let connector: WebSocketConnector;
beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal('WebSocket', Socket);
  Socket.instances = [];
  auth.ready.mockReset().mockResolvedValue('fixture-token');
  for (const method of ['log', 'warn', 'error'] as const) vi.spyOn(console, method).mockImplementation(() => {});
  connector = new WebSocketConnector();
});
afterEach(() => {
  connector.disconnect();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

describe('WebSocketConnector lifecycle', () => {
  it('cancels pending readiness work immediately when the view disconnects', async () => {
    const waits = Array.from({ length: 3 }, () => connector.ensureReady().catch(error => error.message));
    connector.disconnect();
    expect(vi.getTimerCount()).toBe(0);
    expect(await Promise.all(waits)).toEqual(Array(3).fill('WebSocket disconnected'));
    await expect(connector.ensureReady()).rejects.toThrow('WebSocket disconnected');
    expect(vi.getTimerCount()).toBe(0);
  });

  it('settles readiness from socket open and leaves no polling work', async () => {
    const connect = connector.connect();
    await Promise.resolve();
    const waits = [connector.ensureReady(), connector.ensureReady()];
    Socket.instances[0].open();
    await Promise.all([connect, ...waits]);
    expect(vi.getTimerCount()).toBe(0);
    connector.send({ type: 'fixture', timestamp: 0 });
    expect(Socket.instances[0].send).toHaveBeenCalledTimes(2);
    connector.disconnect();
    expect(Socket.instances[0].close).toHaveBeenCalledOnce();
    await vi.advanceTimersByTimeAsync(60_000);
    expect(Socket.instances).toHaveLength(1);
    expect(vi.getTimerCount()).toBe(0);
  });

  it('ignores late socket callbacks after disconnect', async () => {
    const connect = connector.connect().catch(error => error.message);
    await Promise.resolve();
    const socket = Socket.instances[0];
    const lateOpen = socket.onopen!, lateMessage = socket.onmessage!;
    const onMessage = vi.fn();
    connector.onMessage(onMessage);
    connector.disconnect();
    lateOpen();
    lateMessage({ data: JSON.stringify({ type: 'fixture', timestamp: 0 }) });
    expect(connector.isConnected).toBe(false);
    expect(onMessage).not.toHaveBeenCalled();
    expect(socket.send).not.toHaveBeenCalled();
    expect(socket.onopen).toBeNull();
    expect(socket.onmessage).toBeNull();
    expect(socket.onerror).toBeNull();
    expect(await connect).toBe('WebSocket disconnected');
  });

  it('does not resurrect an older token-acquisition attempt after reconnecting', async () => {
    let oldToken!: (token: string) => void, newToken!: (token: string) => void;
    auth.ready.mockImplementationOnce(() => new Promise<string>(resolve => { oldToken = resolve; }))
      .mockImplementationOnce(() => new Promise<string>(resolve => { newToken = resolve; }));
    const oldConnect = connector.connect().catch(error => error.message);
    connector.disconnect();
    const newConnect = connector.connect();
    oldToken('old');
    await Promise.resolve();
    expect(Socket.instances).toHaveLength(0);
    newToken('new');
    await Promise.resolve();
    expect(Socket.instances).toHaveLength(1);
    Socket.instances[0].open();
    await newConnect;
    expect(await oldConnect).toBe('WebSocket disconnected');
    expect(connector.isConnected).toBe(true);
  });

  it('ignores an obsolete close event after a replacement socket connects', async () => {
    const firstConnect = connector.connect();
    await Promise.resolve();
    const first = Socket.instances[0];
    first.open();
    await firstConnect;
    const staleClose = first.onclose!;
    first.remoteClose();
    await vi.advanceTimersByTimeAsync(2000);
    expect(Socket.instances).toHaveLength(2);
    Socket.instances[1].open();
    staleClose();
    expect(connector.isConnected).toBe(true);
    expect(vi.getTimerCount()).toBe(0);
    connector.disconnect();
    expect(Socket.instances[1].close).toHaveBeenCalledOnce();
  });
});
