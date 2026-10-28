import { act, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ReactNode } from 'react';

// @tauri-apps/api is mocked at the two modules the connector uses. `listen` is controllable, so a test
// can hold the listener registration in flight.
const tauri = vi.hoisted(() => ({
  unlisten: vi.fn(),
  invoke: vi.fn(),
  listen: vi.fn(),
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: tauri.invoke }));
vi.mock('@tauri-apps/api/webviewWindow', () => ({
  getCurrentWebviewWindow: () => ({ label: 'main', listen: tauri.listen }),
}));
vi.mock('../resolvePanelId', () => ({ resolvePanelId: () => 'lifecycle-panel' }));

import { getBridge, resetBridge } from '../Bridge';
import { initLogForwarder, getLogForwarder } from '../../logging';
import { installPageLifecycle } from '../pageLifecycle';
import { BridgeProvider, useBridgeContext } from '@/contexts/BridgeContext';
import { _resetRuntimeCache } from '@/config/environment';

const markers = () => window as unknown as { __TAURI_INTERNALS__?: unknown };

let removeLifecycle: () => void;
const wrapper = ({ children }: { children: ReactNode }) => <BridgeProvider>{children}</BridgeProvider>;
const pageHide = (persisted: boolean) => {
  const event = new Event('pagehide');
  Object.defineProperty(event, 'persisted', { value: persisted });
  window.dispatchEvent(event);
};

beforeEach(() => {
  vi.useFakeTimers();
  markers().__TAURI_INTERNALS__ = {};
  _resetRuntimeCache();
  tauri.unlisten.mockReset();
  tauri.invoke.mockReset().mockResolvedValue(undefined);
  tauri.listen.mockReset().mockResolvedValue(tauri.unlisten);
  for (const method of ['log', 'info', 'warn', 'error', 'debug'] as const) vi.spyOn(console, method).mockImplementation(() => {});
  initLogForwarder();
  removeLifecycle = installPageLifecycle();
});
afterEach(() => {
  delete markers().__TAURI_INTERNALS__;
  _resetRuntimeCache();
  removeLifecycle();
  getLogForwarder().dispose();
  resetBridge();
  vi.restoreAllMocks();
  vi.useRealTimers();
});

describe('document connection lifecycle', () => {
  it('opens, uses and closes a mounted bridge without leaving listeners, requests or timers', async () => {
    const view = renderHook(() => useBridgeContext(), { wrapper });
    await act(async () => { await Promise.resolve(); });
    expect(tauri.listen).toHaveBeenCalledOnce();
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
    expect(tauri.unlisten).toHaveBeenCalledOnce();
    // A late callback during teardown cannot create a new singleton/listener.
    expect(getBridge()).toBe(originalBridge);
    await expect(originalBridge.request('LATE_REQUEST')).rejects.toThrow('No bridge available');
    await vi.advanceTimersByTimeAsync(60_000);
    expect(tauri.listen).toHaveBeenCalledOnce();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('cannot register a listener after page teardown while the registration and a send were pending', async () => {
    // Start over, with the registration held in flight: the setup above already connected one.
    resetBridge();
    tauri.listen.mockClear();
    tauri.unlisten.mockClear();
    tauri.invoke.mockClear();
    let finishListen!: (unlisten: () => void) => void;
    tauri.listen.mockImplementationOnce(() => new Promise<() => void>(resolve => { finishListen = resolve; }));
    const view = renderHook(() => useBridgeContext(), { wrapper });
    let response!: Promise<string>;
    act(() => { response = view.result.current.send<string>('FIXTURE_PENDING').catch(error => error.message); });
    await act(async () => { pageHide(false); });
    view.unmount();
    finishListen(tauri.unlisten);
    await Promise.resolve();
    expect(await response).toBe('No bridge available');
    await vi.advanceTimersByTimeAsync(60_000);
    // The late registration was released at once, and nothing was sent through it.
    expect(tauri.unlisten).toHaveBeenCalledOnce();
    expect(tauri.listen).toHaveBeenCalledOnce();
    expect(tauri.invoke).not.toHaveBeenCalled();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('keeps a live background or cached page connected', async () => {
    const view = renderHook(() => useBridgeContext(), { wrapper });
    await act(async () => { await Promise.resolve(); });
    act(() => {
      window.dispatchEvent(new Event('ai-bridge-panel-visibility'));
      pageHide(true);
    });
    expect(view.result.current.isConnected).toBe(true);
    expect(tauri.unlisten).not.toHaveBeenCalled();
    await act(async () => { pageHide(false); });
    view.unmount();
    expect(tauri.unlisten).toHaveBeenCalledOnce();
    expect(vi.getTimerCount()).toBe(0);
  });
});
