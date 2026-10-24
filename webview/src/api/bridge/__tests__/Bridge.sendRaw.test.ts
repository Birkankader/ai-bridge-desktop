import { afterEach, beforeEach, describe, expect, it, vi, type MockInstance } from 'vitest';
import { Bridge } from '../Bridge';
import { IDLE_RECONNECT_STATUS, type Connector, type ReconnectStatus, type ReconnectStatusHandler } from '../Connector';
import { MessageType } from '@/shared';
vi.mock('../authToken', () => ({ ensureAuthTokenReady: () => new Promise(() => {}), authSubprotocols: () => [], isRemoteBlocked: () => false }));

let isConnected: boolean;
let reconnectStatus: ReconnectStatus;
const send = vi.fn();
const retryNow = vi.fn();
const unsubscribeStatus = vi.fn();
const onReconnectStatusChange = vi.fn((_handler: ReconnectStatusHandler) => unsubscribeStatus);
let bridge: Bridge;
let warn: MockInstance;

const message: IPCMessage = { type: MessageType.PANEL_FOCUSED, payload: { panelId: 'p1' }, timestamp: 1 };

beforeEach(() => {
  for (const method of ['log', 'info', 'error', 'debug'] as const) vi.spyOn(console, method).mockImplementation(() => {});
  warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
  isConnected = true;
  reconnectStatus = IDLE_RECONNECT_STATUS;
  send.mockReset();
  retryNow.mockReset();
  onReconnectStatusChange.mockClear();
  const connector: Connector = {
    get isConnected() { return isConnected; },
    get reconnectStatus() { return reconnectStatus; },
    connect: async () => {}, ensureReady: async () => {}, disconnect: () => {},
    send, retryNow, onReconnectStatusChange,
    onConnectionChange: () => () => {}, onMessage: () => () => {},
  };
  bridge = new Bridge(connector);
});

afterEach(() => { bridge.disconnect(); vi.restoreAllMocks(); });

describe('Bridge.sendRaw', () => {
  it('forwards the message unchanged and returns true while connected', () => {
    expect(bridge.sendRaw(message)).toBe(true);
    expect(send).toHaveBeenCalledExactlyOnceWith(message);
    expect(send.mock.calls[0]![0]).toBe(message);
  });

  it('returns false without sending while disconnected', () => {
    isConnected = false;
    expect(bridge.sendRaw(message)).toBe(false);
    expect(send).not.toHaveBeenCalled();
    expect(bridge.lastError).toBeNull();
  });

  it('returns false instead of throwing when the socket refuses the frame', () => {
    const failure = new Error('WebSocket is not connected');
    send.mockImplementation(() => { throw failure; });

    expect(bridge.sendRaw(message)).toBe(false);

    expect(send).toHaveBeenCalledOnce();
    expect(bridge.lastError).toBe(failure);
    expect(warn).toHaveBeenCalled();
  });

  it('wraps a thrown non-Error in an Error for lastError', () => {
    send.mockImplementation(() => { throw 'closing'; });

    expect(bridge.sendRaw(message)).toBe(false);

    expect(bridge.lastError).toBeInstanceOf(Error);
    expect(bridge.lastError?.message).toBe('closing');
  });
});

describe('Bridge reconnect pass-through', () => {
  it('reads the status from the connector, so React sees the connector\'s stable object', () => {
    expect(bridge.reconnectStatus).toBe(IDLE_RECONNECT_STATUS);
    reconnectStatus = { attempt: 2, nextAttemptAt: 123, connecting: false };
    expect(bridge.reconnectStatus).toBe(reconnectStatus);
  });

  it('delegates retryNow to the connector', () => {
    bridge.retryNow();
    expect(retryNow).toHaveBeenCalledOnce();
  });

  it('delegates status subscriptions and hands back the connector\'s unsubscribe', () => {
    const handler = vi.fn();
    const unsubscribe = bridge.onReconnectStatusChange(handler);

    expect(onReconnectStatusChange).toHaveBeenCalledExactlyOnceWith(handler);
    unsubscribe();
    expect(unsubscribeStatus).toHaveBeenCalledOnce();
  });
});
