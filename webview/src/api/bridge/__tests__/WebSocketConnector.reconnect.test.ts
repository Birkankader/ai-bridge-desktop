import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const auth = vi.hoisted(() => ({ ready: vi.fn() }));
vi.mock('../authToken', () => ({
  ensureAuthTokenReady: auth.ready,
  authSubprotocols: () => [], hasPairCode: () => false,
  getPairingStatus: () => ({ state: 'idle' }), persistValidatedToken: vi.fn(), isRemoteBlocked: () => false,
}));
vi.mock('../../../config/environment', () => ({ detectRuntime: () => 'jetbrains' }));
vi.mock('../resolvePanelId', () => ({ resolvePanelId: () => 'reconnect-panel' }));

import { WebSocketConnector } from '../WebSocketConnector';
import { IDLE_RECONNECT_STATUS, type ReconnectStatus } from '../Connector';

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

/** The socket of the newest attempt. */
const latest = () => Socket.instances[Socket.instances.length - 1]!;

let connector: WebSocketConnector;

/** `connect()` and open the first socket, like a healthy page load. */
async function connectAndOpen(): Promise<void> {
  const connecting = connector.connect();
  await vi.advanceTimersByTimeAsync(0);
  latest().open();
  await connecting;
}

/** Let `ms` pass and report how many sockets have been created by then. */
async function socketsAfter(ms: number): Promise<number> {
  await vi.advanceTimersByTimeAsync(ms);
  return Socket.instances.length;
}

function setVisibility(state: 'visible' | 'hidden') {
  Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => state });
}

beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal('WebSocket', Socket);
  vi.spyOn(Math, 'random').mockReturnValue(0.5); // no jitter: delays are exactly 1 s, 2 s, 4 s, ...
  Socket.instances = [];
  auth.ready.mockReset().mockResolvedValue('fixture-token');
  for (const method of ['log', 'warn', 'error'] as const) vi.spyOn(console, method).mockImplementation(() => {});
  connector = new WebSocketConnector();
});

afterEach(() => {
  connector.disconnect();
  Reflect.deleteProperty(document, 'visibilityState');
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

describe('WebSocketConnector reconnect backoff', () => {
  it('waits 1 s, 2 s, 4 s, 8 s and then 15 s between attempts', async () => {
    await connectAndOpen();
    latest().remoteClose();

    // 1 s after the connection dropped.
    expect(await socketsAfter(999)).toBe(1);
    expect(await socketsAfter(1)).toBe(2);

    for (const [index, delay] of [2_000, 4_000, 8_000, 15_000, 15_000].entries()) {
      latest().remoteClose(); // the attempt never opened
      expect(await socketsAfter(delay - 1)).toBe(index + 2);
      expect(await socketsAfter(1)).toBe(index + 3);
    }
  });

  it('starts over at 1 s once a connection has opened', async () => {
    await connectAndOpen();
    latest().remoteClose();
    await vi.advanceTimersByTimeAsync(1_000); // attempt 1
    latest().remoteClose();
    await vi.advanceTimersByTimeAsync(2_000); // attempt 2
    latest().remoteClose();
    await vi.advanceTimersByTimeAsync(4_000); // attempt 3 opens
    expect(Socket.instances).toHaveLength(4);
    latest().open();
    expect(connector.reconnectStatus).toEqual(IDLE_RECONNECT_STATUS);

    latest().remoteClose();
    expect(await socketsAfter(999)).toBe(4);
    expect(await socketsAfter(1)).toBe(5);
  });
});

describe('WebSocketConnector browser signals', () => {
  it('retries at once on `online` and drops the timer it replaces', async () => {
    await connectAndOpen();
    latest().remoteClose();
    expect(vi.getTimerCount()).toBe(1);

    window.dispatchEvent(new Event('online'));
    await vi.advanceTimersByTimeAsync(0);

    expect(Socket.instances).toHaveLength(2);
    expect(vi.getTimerCount()).toBe(0);
    // The original delay elapsing must not create a duplicate attempt.
    expect(await socketsAfter(15_000)).toBe(2);
  });

  it('retries at once when the page becomes visible, and ignores becoming hidden', async () => {
    await connectAndOpen();
    latest().remoteClose();

    setVisibility('hidden');
    document.dispatchEvent(new Event('visibilitychange'));
    await vi.advanceTimersByTimeAsync(0);
    expect(Socket.instances).toHaveLength(1);

    setVisibility('visible');
    document.dispatchEvent(new Event('visibilitychange'));
    await vi.advanceTimersByTimeAsync(0);
    expect(Socket.instances).toHaveLength(2);
  });

  it('does nothing on `online` or visibility while connected or while an attempt is in flight', async () => {
    const connecting = connector.connect();
    await vi.advanceTimersByTimeAsync(0);
    expect(Socket.instances).toHaveLength(1);

    // First attempt still handshaking: no timer is waiting, so nothing to shortcut.
    window.dispatchEvent(new Event('online'));
    await vi.advanceTimersByTimeAsync(0);
    expect(Socket.instances).toHaveLength(1);

    latest().open();
    await connecting;
    setVisibility('visible');
    window.dispatchEvent(new Event('online'));
    document.dispatchEvent(new Event('visibilitychange'));
    await vi.advanceTimersByTimeAsync(0);
    expect(Socket.instances).toHaveLength(1);
  });

  it('stops listening once the connector is disconnected, and listens again after connect()', async () => {
    await connectAndOpen();
    latest().remoteClose();
    connector.disconnect();

    window.dispatchEvent(new Event('online'));
    setVisibility('visible');
    document.dispatchEvent(new Event('visibilitychange'));
    await vi.advanceTimersByTimeAsync(0);
    expect(Socket.instances).toHaveLength(1);

    await connectAndOpen();
    expect(Socket.instances).toHaveLength(2);
    latest().remoteClose();
    window.dispatchEvent(new Event('online'));
    await vi.advanceTimersByTimeAsync(0);
    expect(Socket.instances).toHaveLength(3);
  });
});

describe('WebSocketConnector.retryNow', () => {
  it('attempts immediately but keeps the counter, so a failed manual try continues the backoff', async () => {
    await connectAndOpen();
    latest().remoteClose(); // attempt 1 scheduled

    connector.retryNow();
    await vi.advanceTimersByTimeAsync(0);
    expect(Socket.instances).toHaveLength(2);

    latest().remoteClose(); // fails: attempt 2 is next, 2 s away, not 1 s
    expect(await socketsAfter(1_999)).toBe(2);
    expect(await socketsAfter(1)).toBe(3);
  });

  it('is a no-op while connected', async () => {
    await connectAndOpen();
    connector.retryNow();
    await vi.advanceTimersByTimeAsync(0);
    expect(Socket.instances).toHaveLength(1);
    expect(connector.isConnected).toBe(true);
  });

  it('is a no-op while an attempt is already in flight', async () => {
    await connectAndOpen();
    latest().remoteClose();
    connector.retryNow();
    await vi.advanceTimersByTimeAsync(0);
    expect(Socket.instances).toHaveLength(2); // handshake of attempt 1 is pending

    connector.retryNow();
    connector.retryNow();
    await vi.advanceTimersByTimeAsync(0);
    expect(Socket.instances).toHaveLength(2);
  });

  it('is a no-op after disconnect()', async () => {
    await connectAndOpen();
    latest().remoteClose();
    connector.disconnect();
    connector.retryNow();
    await vi.advanceTimersByTimeAsync(0);
    expect(Socket.instances).toHaveLength(1);
  });
});

describe('WebSocketConnector.reconnectStatus', () => {
  it('starts idle', () => {
    expect(connector.reconnectStatus).toEqual({ attempt: 0, nextAttemptAt: null, connecting: false });
  });

  it('follows the attempt lifecycle and notifies once per change', async () => {
    const seen: ReconnectStatus[] = [];
    connector.onReconnectStatusChange((status) => seen.push(status));
    const start = Date.now();

    const connecting = connector.connect();
    await vi.advanceTimersByTimeAsync(0);
    expect(connector.reconnectStatus).toEqual({ attempt: 0, nextAttemptAt: null, connecting: true });

    latest().open();
    await connecting;
    expect(connector.reconnectStatus).toEqual({ attempt: 0, nextAttemptAt: null, connecting: false });

    latest().remoteClose();
    expect(connector.reconnectStatus).toEqual({ attempt: 1, nextAttemptAt: start + 1_000, connecting: false });

    await vi.advanceTimersByTimeAsync(1_000);
    expect(connector.reconnectStatus).toEqual({ attempt: 1, nextAttemptAt: null, connecting: true });

    latest().remoteClose();
    expect(connector.reconnectStatus).toEqual({ attempt: 2, nextAttemptAt: start + 1_000 + 2_000, connecting: false });

    await vi.advanceTimersByTimeAsync(2_000);
    latest().open();
    expect(connector.reconnectStatus).toEqual({ attempt: 0, nextAttemptAt: null, connecting: false });

    expect(seen.map(({ attempt, nextAttemptAt, connecting }) => [attempt, nextAttemptAt !== null, connecting])).toEqual([
      [0, false, true], // connect()
      [0, false, false], // open
      [1, true, false], // dropped, retry scheduled
      [1, false, true], // retrying
      [2, true, false], // failed again
      [2, false, true], // retrying
      [0, false, false], // open
    ]);
  });

  it('returns the same object until something changes, and no-op calls do not notify', async () => {
    const handler = vi.fn();
    await connectAndOpen();
    connector.onReconnectStatusChange(handler);

    const before = connector.reconnectStatus;
    expect(connector.reconnectStatus).toBe(before);
    connector.retryNow(); // connected: nothing changes
    expect(connector.reconnectStatus).toBe(before);
    expect(handler).not.toHaveBeenCalled();

    latest().remoteClose();
    expect(connector.reconnectStatus).not.toBe(before);
    expect(handler).toHaveBeenCalledTimes(1);
    expect(handler).toHaveBeenCalledWith(connector.reconnectStatus);
  });

  it('stops notifying a handler that unsubscribed, and survives a handler that throws', async () => {
    const thrower = vi.fn(() => { throw new Error('handler failed'); });
    const kept = vi.fn();
    const removed = vi.fn();
    connector.onReconnectStatusChange(thrower);
    connector.onReconnectStatusChange(kept);
    connector.onReconnectStatusChange(removed)();

    await connectAndOpen();

    expect(thrower).toHaveBeenCalled();
    expect(kept).toHaveBeenCalled();
    expect(removed).not.toHaveBeenCalled();
    expect(connector.isConnected).toBe(true);
  });

  it('disconnect() goes idle, leaves no timer behind and restarts the backoff', async () => {
    await connectAndOpen();
    latest().remoteClose();
    await vi.advanceTimersByTimeAsync(1_000);
    latest().remoteClose(); // attempt 2 waiting
    expect(connector.reconnectStatus.attempt).toBe(2);

    connector.disconnect();
    expect(connector.reconnectStatus).toEqual(IDLE_RECONNECT_STATUS);
    expect(vi.getTimerCount()).toBe(0);

    // A later connect() begins at the first step again, not at 4 s.
    const connecting = connector.connect().catch(() => undefined);
    await vi.advanceTimersByTimeAsync(0);
    latest().open();
    await connecting;
    const sockets = Socket.instances.length;
    latest().remoteClose();
    expect(await socketsAfter(999)).toBe(sockets);
    expect(await socketsAfter(1)).toBe(sockets + 1);
  });
});
