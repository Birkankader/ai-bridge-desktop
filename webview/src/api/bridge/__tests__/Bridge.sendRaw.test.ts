import { afterEach, beforeEach, describe, expect, it, vi, type MockInstance } from 'vitest';
import { Bridge } from '../Bridge';
import type { Connector } from '../Connector';
import { MessageType } from '@/shared';

let isConnected: boolean;
const send = vi.fn();
let bridge: Bridge;
let warn: MockInstance;

const message: IPCMessage = { type: MessageType.PANEL_FOCUSED, payload: { panelId: 'p1' }, timestamp: 1 };

beforeEach(() => {
  for (const method of ['log', 'info', 'error', 'debug'] as const) vi.spyOn(console, method).mockImplementation(() => {});
  warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
  isConnected = true;
  send.mockReset();
  const connector: Connector = {
    get isConnected() { return isConnected; },
    connect: async () => {}, ensureReady: async () => {}, disconnect: () => {},
    send,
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

  it('returns false instead of throwing when the transport refuses the message', () => {
    const failure = new Error('Tauri IPC is not connected');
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
