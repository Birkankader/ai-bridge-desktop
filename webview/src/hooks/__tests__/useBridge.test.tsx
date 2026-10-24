import { StrictMode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, renderHook } from '@testing-library/react';
import { Bridge } from '../../api/bridge/Bridge';
import { IDLE_RECONNECT_STATUS, type ConnectionChangeHandler, type Connector, type RawMessageHandler } from '../../api/bridge/Connector';
import { MessageType } from '@/shared';

// useBridge reads the process-wide singleton; hand it a real Bridge over a connector the test drives.
const holder = vi.hoisted(() => ({ bridge: null as unknown as import('../../api/bridge/Bridge').Bridge }));
vi.mock('../../api/bridge/Bridge', async importOriginal => {
  const actual = await importOriginal<typeof import('../../api/bridge/Bridge')>();
  return { ...actual, getBridge: () => holder.bridge };
});
vi.mock('../../api/bridge/authToken', () => ({ ensureAuthTokenReady: () => new Promise(() => {}), authSubprotocols: () => [], isRemoteBlocked: () => false }));

import { useBridge } from '../useBridge';

let isConnected: boolean;
let sent: IPCMessage[];
let sendImpl: (message: IPCMessage) => void;
let connectionHandlers: Set<ConnectionChangeHandler>;
let receive: RawMessageHandler;
let bridge: Bridge;

/** The connector reports a connection change: flips the flag first, like the real socket does. */
function setConnection(connected: boolean) {
  act(() => {
    isConnected = connected;
    connectionHandlers.forEach(handler => handler(connected));
  });
}

function createBridge(): Bridge {
  const connector: Connector = {
    get isConnected() { return isConnected; },
    connect: async () => {}, disconnect: () => {}, ensureReady: async () => {},
    send: message => sendImpl(message),
    onConnectionChange: handler => { connectionHandlers.add(handler); return () => { connectionHandlers.delete(handler); }; },
    onMessage: handler => { receive = handler; return () => {}; },
    reconnectStatus: IDLE_RECONNECT_STATUS, onReconnectStatusChange: () => () => {}, retryNow: () => {},
  };
  return new Bridge(connector);
}

beforeEach(() => {
  for (const method of ['log', 'info', 'warn', 'error', 'debug'] as const) vi.spyOn(console, method).mockImplementation(() => {});
  isConnected = false;
  sent = [];
  sendImpl = message => { sent.push(message); };
  connectionHandlers = new Set();
  bridge = createBridge();
  holder.bridge = bridge;
});

afterEach(() => {
  bridge.disconnect();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe('useBridge connection state', () => {
  it('starts from the bridge state, connected or not', () => {
    const down = renderHook(() => useBridge());
    expect(down.result.current.isConnected).toBe(false);
    down.unmount();

    isConnected = true;
    const up = renderHook(() => useBridge());
    expect(up.result.current.isConnected).toBe(true);
  });

  it('follows the connection-change events in both directions', () => {
    const { result } = renderHook(() => useBridge());

    setConnection(true);
    expect(result.current.isConnected).toBe(true);

    setConnection(false);
    expect(result.current.isConnected).toBe(false);

    setConnection(true);
    expect(result.current.isConnected).toBe(true);
  });

  it('subscribes once and unsubscribes on unmount, also under StrictMode', () => {
    const { unmount } = renderHook(() => useBridge(), { wrapper: StrictMode });
    // The bridge itself holds the single connector-level subscription.
    expect(connectionHandlers.size).toBe(1);

    const hookSubscriptions = () => (bridge as unknown as { connectionChangeHandlers: Set<unknown> }).connectionChangeHandlers.size;
    expect(hookSubscriptions()).toBe(1);

    unmount();

    expect(hookSubscriptions()).toBe(0);
  });
});

describe('useBridge send', () => {
  it('resolves with the ACK payload and passes type, payload and options to the bridge', async () => {
    isConnected = true;
    const request = vi.spyOn(bridge, 'request');
    const { result } = renderHook(() => useBridge());

    let outcome: Promise<unknown>;
    act(() => { outcome = result.current.send(MessageType.GET_VERSION, { a: 1 }, { timeout: 1234 }); });
    expect(request).toHaveBeenCalledExactlyOnceWith(MessageType.GET_VERSION, { a: 1 }, { timeout: 1234 });

    receive({ type: MessageType.ACK, requestId: sent[0]!.requestId, payload: { version: '1.2.3' }, timestamp: 0 });

    await expect(outcome!).resolves.toEqual({ version: '1.2.3' });
    expect(result.current.lastError).toBeNull();
  });

  it('defaults the payload to an empty object', async () => {
    isConnected = true;
    const request = vi.spyOn(bridge, 'request');
    const { result } = renderHook(() => useBridge());

    await act(async () => {
      const outcome = result.current.send(MessageType.GET_VERSION);
      receive({ type: MessageType.ACK, requestId: sent[0]!.requestId, payload: {}, timestamp: 0 });
      await outcome;
    });

    expect(request).toHaveBeenCalledWith(MessageType.GET_VERSION, {}, undefined);
    expect(sent[0]!.payload).toEqual({});
  });

  it('records lastError and re-throws the original error when the request fails', async () => {
    isConnected = true;
    const failure = new Error('WebSocket is not connected');
    sendImpl = () => { throw failure; };
    const { result } = renderHook(() => useBridge());

    let caught: unknown;
    await act(async () => {
      try { await result.current.send(MessageType.GET_VERSION); } catch (error) { caught = error; }
    });

    expect(caught).toBe(failure);
    expect(result.current.lastError).toBe(failure);
  });

  it('wraps a non-Error rejection for lastError but re-throws what was thrown', async () => {
    isConnected = true;
    sendImpl = () => { throw 'socket closing'; };
    const { result } = renderHook(() => useBridge());

    let caught: unknown;
    await act(async () => {
      try { await result.current.send(MessageType.GET_VERSION); } catch (error) { caught = error; }
    });

    expect(caught).toBe('socket closing');
    expect(result.current.lastError).toBeInstanceOf(Error);
    expect(result.current.lastError?.message).toBe('socket closing');
  });

  it('clears lastError once the connection comes back, but not on a disconnect', async () => {
    isConnected = true;
    sendImpl = () => { throw new Error('boom'); };
    const { result } = renderHook(() => useBridge());
    await act(async () => { await result.current.send(MessageType.GET_VERSION).catch(() => {}); });
    expect(result.current.lastError).not.toBeNull();

    setConnection(false);
    expect(result.current.lastError).not.toBeNull();

    setConnection(true);
    expect(result.current.lastError).toBeNull();
  });
});

describe('useBridge sendRaw', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(1_700_000_000_000);
  });

  it('forwards { type, payload, timestamp } and returns true while connected', () => {
    isConnected = true;
    const { result } = renderHook(() => useBridge());

    const delivered = result.current.sendRaw(MessageType.PANEL_FOCUSED, { panelId: 'p1' });

    expect(delivered).toBe(true);
    expect(sent).toEqual([{ type: MessageType.PANEL_FOCUSED, payload: { panelId: 'p1' }, timestamp: 1_700_000_000_000 }]);
  });

  it('sends an empty payload when none is given', () => {
    isConnected = true;
    const { result } = renderHook(() => useBridge());

    result.current.sendRaw(MessageType.PANEL_FOCUSED);

    expect(sent[0]).toMatchObject({ type: MessageType.PANEL_FOCUSED, payload: {} });
  });

  it('returns false and sends nothing while disconnected', () => {
    const { result } = renderHook(() => useBridge());

    expect(result.current.sendRaw(MessageType.PANEL_FOCUSED, { panelId: 'p1' })).toBe(false);

    expect(sent).toHaveLength(0);
  });

  it('returns false instead of throwing when the socket refuses the frame', () => {
    isConnected = true;
    sendImpl = () => { throw new Error('closing'); };
    const { result } = renderHook(() => useBridge());

    expect(() => result.current.sendRaw(MessageType.PANEL_FOCUSED)).not.toThrow();
    expect(result.current.sendRaw(MessageType.PANEL_FOCUSED)).toBe(false);
  });

  it('notices a reconnect: the same function starts delivering again', () => {
    const { result } = renderHook(() => useBridge());
    const { sendRaw } = result.current;
    expect(sendRaw(MessageType.PANEL_FOCUSED)).toBe(false);

    setConnection(true);

    expect(sendRaw(MessageType.PANEL_FOCUSED)).toBe(true);
    expect(sent).toHaveLength(1);
  });
});

describe('useBridge subscribe', () => {
  it('delivers matching messages to the handler until the returned function is called', () => {
    const { result } = renderHook(() => useBridge());
    const handler = vi.fn();

    const unsubscribe = result.current.subscribe(MessageType.IDE_ROOT, handler);
    receive({ type: MessageType.IDE_ROOT, payload: { ideRoot: '/p' }, timestamp: 1 });
    receive({ type: MessageType.CLI_EVENT, payload: {}, timestamp: 2 });
    expect(handler).toHaveBeenCalledExactlyOnceWith({ type: MessageType.IDE_ROOT, payload: { ideRoot: '/p' }, timestamp: 1 });

    unsubscribe();
    receive({ type: MessageType.IDE_ROOT, payload: {}, timestamp: 3 });
    expect(handler).toHaveBeenCalledOnce();
  });
});

describe('useBridge identity', () => {
  it('returns the same object across re-renders while nothing changed', () => {
    const { result, rerender } = renderHook(() => useBridge());
    const first = result.current;

    rerender();
    rerender();

    expect(result.current).toBe(first);
    expect(result.current.send).toBe(first.send);
    expect(result.current.sendRaw).toBe(first.sendRaw);
    expect(result.current.subscribe).toBe(first.subscribe);
  });

  it('returns a new object when the connection state changes, with the same stable functions', () => {
    const { result } = renderHook(() => useBridge());
    const first = result.current;

    setConnection(true);

    expect(result.current).not.toBe(first);
    expect(result.current.isConnected).toBe(true);
    expect(result.current.send).toBe(first.send);
    expect(result.current.sendRaw).toBe(first.sendRaw);
    expect(result.current.subscribe).toBe(first.subscribe);
  });
});
