import { afterEach, describe, expect, it, vi } from 'vitest';
import { createStartupRecorder, installStartupDiagnostics, markHistoryCommitted, markStartup } from '../startupDiagnostics';

let stop: (() => void) | undefined;
afterEach(() => {
  stop?.();
  stop = undefined;
  history.replaceState(null, '', '/');
  delete window.__aiBridgePerformance;
  vi.unstubAllGlobals();
});

describe('local startup diagnostics', () => {
  it('does no observation or recording unless explicitly enabled', () => {
    const observer = vi.fn();
    vi.stubGlobal('PerformanceObserver', observer);
    stop = installStartupDiagnostics();
    markStartup('module-ready');
    expect(observer).not.toHaveBeenCalled();
    expect(window.__aiBridgePerformance).toBeUndefined();
  });

  it('keeps the first milestone through StrictMode, reconnects and later renders', () => {
    let clock = 10;
    const recorder = createStartupRecorder(() => clock, 1234);
    recorder.mark('websocket-connected');
    clock = 500;
    recorder.mark('websocket-connected');
    recorder.mark('send-ready');
    expect(recorder.snapshot()).toMatchObject({ id: 'page-1234', documentStartMs: 0,
      milestones: { 'websocket-connected': 10, 'send-ready': 500 } });
  });

  it('bounds long-task history while preserving aggregate counts and protects snapshots', () => {
    const recorder = createStartupRecorder(() => 0, 1);
    for (let index = 0; index < 1000; index++) recorder.addLongTask(index * 60, 60);
    recorder.addLongTask(0, NaN);
    recorder.addLongTask(0, -1);
    const snapshot = recorder.snapshot();
    expect(snapshot.longTasks).toHaveLength(128);
    expect(snapshot.longTaskCount).toBe(1000);
    expect(snapshot.longTaskTotalMs).toBe(60000);
    snapshot.longTasks[0].durationMs = 0;
    expect(recorder.snapshot().longTasks[0].durationMs).toBe(60);
  });

  it('works without long-task support and never labels an empty initial render as loaded history', () => {
    history.replaceState(null, '', '/?diagnostics=performance');
    vi.stubGlobal('PerformanceObserver', undefined);
    stop = installStartupDiagnostics();
    markHistoryCommitted();
    expect(window.__aiBridgePerformance?.snapshot().milestones).toEqual({});
    markStartup('history-received');
    markHistoryCommitted();
    expect(window.__aiBridgePerformance?.snapshot().milestones).toHaveProperty('history-committed');
  });

  it('disconnects the observer on pagehide and stops accumulating samples', () => {
    history.replaceState(null, '', '/?diagnostics=performance');
    const observe = vi.fn();
    const disconnect = vi.fn();
    vi.stubGlobal('PerformanceObserver', class { observe = observe; disconnect = disconnect; });
    stop = installStartupDiagnostics();
    expect(observe).toHaveBeenCalledWith({ type: 'longtask', buffered: true });
    window.dispatchEvent(new Event('pagehide'));
    expect(disconnect).toHaveBeenCalledOnce();
    markStartup('send-ready');
    expect(window.__aiBridgePerformance?.snapshot().milestones).not.toHaveProperty('send-ready');
  });

  it('keeps recording when the page is preserved in the back-forward cache', () => {
    history.replaceState(null, '', '/?diagnostics=performance');
    const disconnect = vi.fn();
    vi.stubGlobal('PerformanceObserver', class { observe = vi.fn(); disconnect = disconnect; });
    stop = installStartupDiagnostics();
    window.dispatchEvent(new PageTransitionEvent('pagehide', { persisted: true }));
    expect(disconnect).not.toHaveBeenCalled();
    markStartup('send-ready');
    expect(window.__aiBridgePerformance?.snapshot().milestones).toHaveProperty('send-ready');
    window.dispatchEvent(new PageTransitionEvent('pagehide', { persisted: false }));
    expect(disconnect).toHaveBeenCalledOnce();
    markStartup('history-received');
    expect(window.__aiBridgePerformance?.snapshot().milestones).not.toHaveProperty('history-received');
  });
});
