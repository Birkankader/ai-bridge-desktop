import { act, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ReactNode } from 'react';

const auth = vi.hoisted(() => ({ ready: vi.fn() }));
vi.mock('../authToken', () => ({
  ensureAuthTokenReady: auth.ready,
  authSubprotocols: () => [], hasPairCode: () => false,
  getPairingStatus: () => ({ state: 'idle' }), persistValidatedToken: vi.fn(), isRemoteBlocked: () => false,
}));
vi.mock('../../../config/environment', () => ({ detectRuntime: () => 'jetbrains' }));
vi.mock('../resolvePanelId', () => ({ resolvePanelId: () => 'lifecycle-panel' }));

import { getBridge, resetBridge } from '../Bridge';
import { initLogForwarder, getLogForwarder } from '../../logging';
import { installPageLifecycle } from '../pageLifecycle';
import { BridgeProvider, useBridgeContext } from '@/contexts/BridgeContext';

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
  constructor(public url: string) { Socket.instances.push(this); }
  open() { this.readyState = Socket.OPEN; this.onopen?.(); }
}

let removeLifecycle: () => void;
const wrapper = ({ children }: { children: ReactNode }) => <BridgeProvider>{children}</BridgeProvider>;
const pageHide = (persisted: boolean) => {
  const event = new Event('pagehide');
  Object.defineProperty(event, 'persisted', { value: persisted });
  window.dispatchEvent(event);
};

beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal('WebSocket', Socket);
  Socket.instances = [];
  auth.ready.mockReset().mockResolvedValue('fixture-token');
  for (const method of ['log', 'info', 'warn', 'error', 'debug'] as const) vi.spyOn(console, method).mockImplementation(() => {});
  initLogForwarder();
  removeLifecycle = installPageLifecycle();
});
afterEach(() => {
  removeLifecycle();
  getLogForwarder().dispose();
  resetBridge();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

describe('document connection lifecycle', () => {
  it('opens, uses and closes a mounted bridge without leaving sockets, requests or reconnect timers', async () => {
    const view = renderHook(() => useBridgeContext(), { wrapper });
    await act(async () => { await Promise.resolve(); });
    expect(Socket.instances).toHaveLength(2);
    act(() => { for (const socket of Socket.instances) socket.open(); });
    expect(view.result.current.isConnected).toBe(true);
    const originalBridge = getBridge();
    const disconnect = vi.spyOn(originalBridge, 'disconnect');
    // Reinstallation replaces the old handler instead of stacking it on HMR.
    removeLifecycle = installPageLifecycle();
    let response!: Promise<string>;
    act(() => { response = view.result.current.send<string>('FIXTURE_PENDING').catch(error => error.message); });
    console.log('fixture log awaiting its batch');
    expect(vi.getTimerCount()).toBeGreaterThan(0);
    await act(async () => { pageHide(false); });
    view.unmount();
    expect(await response).toBe('Bridge disconnected');
    expect(disconnect).toHaveBeenCalledOnce();
    expect(vi.getTimerCount()).toBe(0);
    for (const socket of Socket.instances) expect(socket.close).toHaveBeenCalledOnce();
    // A late callback during teardown cannot create a new singleton/socket.
    expect(getBridge()).toBe(originalBridge);
    await expect(originalBridge.request('LATE_REQUEST')).rejects.toThrow('No bridge available');
    await vi.advanceTimersByTimeAsync(60_000);
    expect(Socket.instances).toHaveLength(2);
    expect(vi.getTimerCount()).toBe(0);
  });

  it('cannot open a socket after page teardown while authentication and a send were pending', async () => {
    let finishAuth!: (token: string) => void;
    auth.ready.mockImplementationOnce(() => new Promise<string>(resolve => { finishAuth = resolve; }));
    const view = renderHook(() => useBridgeContext(), { wrapper });
    let response!: Promise<string>;
    act(() => { response = view.result.current.send<string>('FIXTURE_PENDING').catch(error => error.message); });
    await act(async () => { pageHide(false); });
    view.unmount();
    finishAuth('late-fixture-token');
    await Promise.resolve();
    expect(await response).toBe('No bridge available');
    await vi.advanceTimersByTimeAsync(60_000);
    expect(Socket.instances.some(socket => socket.url.includes('/ws?'))).toBe(false);
    for (const socket of Socket.instances) expect(socket.close).toHaveBeenCalledOnce();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('keeps a live background or cached page connected and permits its normal reconnect', async () => {
    const view = renderHook(() => useBridgeContext(), { wrapper });
    await act(async () => { await Promise.resolve(); });
    act(() => { for (const socket of Socket.instances) socket.open(); });
    const control = Socket.instances.find(socket => socket.url.includes('/ws?'))!;
    act(() => {
      window.dispatchEvent(new Event('ai-bridge-panel-visibility'));
      pageHide(true);
    });
    expect(view.result.current.isConnected).toBe(true);
    for (const socket of Socket.instances) expect(socket.close).not.toHaveBeenCalled();
    act(() => { control.readyState = 3; control.onclose?.(); });
    await act(async () => { await vi.advanceTimersByTimeAsync(2000); });
    expect(Socket.instances).toHaveLength(3);
    act(() => { Socket.instances[2].open(); });
    expect(view.result.current.isConnected).toBe(true);
    await act(async () => { pageHide(false); });
    view.unmount();
    expect(vi.getTimerCount()).toBe(0);
  });
});
