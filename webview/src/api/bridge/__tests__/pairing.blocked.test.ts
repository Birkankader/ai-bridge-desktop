import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

// The access gate in front of the control channel: a remote device whose pairing failed, or that never
// paired, must not open a socket, and must not be woken into one by browser signals either.
const auth = vi.hoisted(() => ({
  ready: vi.fn(),
  hasPairCode: vi.fn(),
  pairingStatus: vi.fn(),
  remoteBlocked: vi.fn(),
  subprotocols: vi.fn(),
}));
vi.mock('../authToken', () => ({
  ensureAuthTokenReady: auth.ready,
  authSubprotocols: auth.subprotocols,
  hasPairCode: auth.hasPairCode,
  getPairingStatus: auth.pairingStatus,
  persistValidatedToken: vi.fn(),
  isRemoteBlocked: auth.remoteBlocked,
}));
vi.mock('../../../config/environment', () => ({ detectRuntime: () => 'browser' }));
vi.mock('../resolvePanelId', () => ({ resolvePanelId: () => 'panel-under-test' }));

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
  constructor(readonly url: string, readonly protocols?: string | string[]) { Socket.instances.push(this); }
  open() { this.readyState = Socket.OPEN; this.onopen?.(); }
  remoteClose() { this.readyState = 3; this.onclose?.(); }
}

const IDLE = { attempt: 0, nextAttemptAt: null, connecting: false };

let connector: WebSocketConnector;

function setVisibility(state: 'visible' | 'hidden') {
  Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => state });
}

/** Everything the browser can throw at a connector to make it retry. */
async function fireBrowserSignals() {
  window.dispatchEvent(new Event('online'));
  setVisibility('visible');
  document.dispatchEvent(new Event('visibilitychange'));
  await vi.advanceTimersByTimeAsync(0);
}

/** Pairing failed for a `?pair=` code and there is no token to fall back on. */
function pairingFailed() {
  auth.ready.mockResolvedValue('');
  auth.hasPairCode.mockReturnValue(true);
  auth.pairingStatus.mockReturnValue({ state: 'failed', reason: 'expired' });
  auth.remoteBlocked.mockReturnValue(false);
}

/** A remote device with neither a token nor a pairing code. */
function unpairedRemote() {
  auth.ready.mockResolvedValue('');
  auth.hasPairCode.mockReturnValue(false);
  auth.pairingStatus.mockReturnValue({ state: 'idle', reason: null });
  auth.remoteBlocked.mockReturnValue(true);
}

function paired(token = 'tok-123') {
  auth.ready.mockResolvedValue(token);
  auth.hasPairCode.mockReturnValue(false);
  auth.pairingStatus.mockReturnValue({ state: 'paired', reason: null });
  auth.remoteBlocked.mockReturnValue(false);
  auth.subprotocols.mockReturnValue(['ai-bridge-auth', token]);
}

beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal('WebSocket', Socket);
  Socket.instances = [];
  auth.ready.mockReset();
  auth.hasPairCode.mockReset().mockReturnValue(false);
  auth.pairingStatus.mockReset().mockReturnValue({ state: 'idle', reason: null });
  auth.remoteBlocked.mockReset().mockReturnValue(false);
  auth.subprotocols.mockReset().mockReturnValue([]);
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

describe('WebSocketConnector - pairing failed', () => {
  it('rejects connect(), opens no socket and schedules no retry', async () => {
    pairingFailed();

    await expect(connector.connect()).rejects.toThrow('Remote pairing failed');

    expect(Socket.instances).toHaveLength(0);
    expect(vi.getTimerCount()).toBe(0);
    expect(connector.isConnected).toBe(false);
  });

  it('reports a status with nothing scheduled and nothing in flight', async () => {
    pairingFailed();

    await expect(connector.connect()).rejects.toThrow('Remote pairing failed');

    expect(connector.reconnectStatus.nextAttemptAt).toBeNull();
    expect(connector.reconnectStatus).toEqual(IDLE);
  });

  it('stays closed however long it waits', async () => {
    pairingFailed();
    await expect(connector.connect()).rejects.toThrow('Remote pairing failed');

    await vi.advanceTimersByTimeAsync(10 * 60_000);

    expect(Socket.instances).toHaveLength(0);
    expect(auth.ready).toHaveBeenCalledOnce();
  });

  it('is not woken by the browser coming back online or the page becoming visible', async () => {
    pairingFailed();
    await expect(connector.connect()).rejects.toThrow('Remote pairing failed');

    await fireBrowserSignals();
    await fireBrowserSignals();

    expect(Socket.instances).toHaveLength(0);
    expect(auth.ready).toHaveBeenCalledOnce();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('re-checks on an explicit retryNow(), finds the same refusal, and still opens nothing', async () => {
    pairingFailed();
    await expect(connector.connect()).rejects.toThrow('Remote pairing failed');

    connector.retryNow();
    await vi.advanceTimersByTimeAsync(0);

    expect(auth.ready).toHaveBeenCalledTimes(2);
    expect(Socket.instances).toHaveLength(0);
    expect(connector.reconnectStatus).toEqual(IDLE);
    expect(vi.getTimerCount()).toBe(0);
  });

  it('does not schedule a reconnect when an established socket drops after pairing failed', async () => {
    paired();
    const connecting = connector.connect();
    await vi.advanceTimersByTimeAsync(0);
    Socket.instances[0]!.open();
    await connecting;

    auth.hasPairCode.mockReturnValue(true);
    auth.pairingStatus.mockReturnValue({ state: 'failed', reason: 'locked' });
    Socket.instances[0]!.remoteClose();

    expect(vi.getTimerCount()).toBe(0);
    expect(connector.reconnectStatus.nextAttemptAt).toBeNull();
    await fireBrowserSignals();
    await vi.advanceTimersByTimeAsync(60_000);
    expect(Socket.instances).toHaveLength(1);
  });

  it('can connect again later when a token becomes available (a fresh page with a new code)', async () => {
    pairingFailed();
    await expect(connector.connect()).rejects.toThrow('Remote pairing failed');

    paired('fresh-token');
    const connecting = connector.connect();
    await vi.advanceTimersByTimeAsync(0);
    expect(Socket.instances).toHaveLength(1);
    Socket.instances[0]!.open();
    await connecting;

    expect(connector.isConnected).toBe(true);
  });
});

describe('WebSocketConnector - unpaired remote device', () => {
  it('rejects connect() as forbidden, opens no socket and schedules no retry', async () => {
    unpairedRemote();

    await expect(connector.connect()).rejects.toThrow('Forbidden: unpaired remote device');

    expect(Socket.instances).toHaveLength(0);
    expect(vi.getTimerCount()).toBe(0);
    expect(connector.reconnectStatus).toEqual(IDLE);
  });

  it('is not woken by browser signals either', async () => {
    unpairedRemote();
    await expect(connector.connect()).rejects.toThrow('Forbidden: unpaired remote device');

    await fireBrowserSignals();
    await vi.advanceTimersByTimeAsync(10 * 60_000);

    expect(Socket.instances).toHaveLength(0);
    expect(auth.ready).toHaveBeenCalledOnce();
  });

  it('does not schedule a reconnect when an established socket drops and the device turns out to be blocked', async () => {
    paired();
    const connecting = connector.connect();
    await vi.advanceTimersByTimeAsync(0);
    Socket.instances[0]!.open();
    await connecting;

    auth.remoteBlocked.mockReturnValue(true);
    Socket.instances[0]!.remoteClose();

    expect(vi.getTimerCount()).toBe(0);
    expect(connector.reconnectStatus.nextAttemptAt).toBeNull();
    await fireBrowserSignals();
    expect(Socket.instances).toHaveLength(1);
  });

  it('blocks only without a token: with one, the same remote device connects', async () => {
    auth.ready.mockResolvedValue('stored-token');
    auth.remoteBlocked.mockReturnValue(true); // would be blocked if the token were missing
    auth.subprotocols.mockReturnValue(['ai-bridge-auth', 'stored-token']);

    const connecting = connector.connect();
    await vi.advanceTimersByTimeAsync(0);
    expect(Socket.instances).toHaveLength(1);
    Socket.instances[0]!.open();
    await connecting;

    expect(connector.isConnected).toBe(true);
  });
});

describe('WebSocketConnector - paired', () => {
  it('opens the socket with the auth subprotocols and keeps the token out of the URL', async () => {
    paired('tok-123');

    const connecting = connector.connect();
    await vi.advanceTimersByTimeAsync(0);
    Socket.instances[0]!.open();
    await connecting;

    expect(Socket.instances).toHaveLength(1);
    const socket = Socket.instances[0]!;
    expect(socket.protocols).toEqual(['ai-bridge-auth', 'tok-123']);
    expect(auth.subprotocols).toHaveBeenCalled();

    const url = new URL(socket.url);
    expect(url.pathname).toBe('/ws');
    expect(url.searchParams.get('env')).toBe('browser');
    expect(url.searchParams.get('panelId')).toBe('panel-under-test');
    expect(socket.url).not.toContain('tok-123');
    expect(url.searchParams.has('token')).toBe(false);
    expect([...url.searchParams.keys()].sort()).toEqual(['env', 'panelId']);
  });

  it('asks for the subprotocols again on every attempt, so a replaced token is used by the next one', async () => {
    paired('first');
    const connecting = connector.connect();
    await vi.advanceTimersByTimeAsync(0);
    Socket.instances[0]!.open();
    await connecting;

    auth.subprotocols.mockReturnValue(['ai-bridge-auth', 'second']);
    Socket.instances[0]!.remoteClose();
    await vi.advanceTimersByTimeAsync(2_000);

    expect(Socket.instances).toHaveLength(2);
    expect(Socket.instances[0]!.protocols).toEqual(['ai-bridge-auth', 'first']);
    expect(Socket.instances[1]!.protocols).toEqual(['ai-bridge-auth', 'second']);
  });
});
