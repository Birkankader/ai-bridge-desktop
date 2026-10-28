import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

// The Bridge the forwarder reaches through getBridge(): connection state, its subscribers, sendRaw.
const bridge = vi.hoisted(() => {
  const state = {
    isConnected: false,
    handlers: new Set<(connected: boolean) => void>(),
    sendRaw: vi.fn(),
    onConnectionChange(handler: (connected: boolean) => void) {
      state.handlers.add(handler);
      return () => {
        state.handlers.delete(handler);
      };
    },
    setConnected(connected: boolean) {
      state.isConnected = connected;
      state.handlers.forEach((handler) => handler(connected));
    },
  };
  return state;
});
vi.mock('../../bridge/Bridge', () => ({ getBridge: () => bridge }));

import { LogForwarder } from '../LogForwarder';

let forwarder: LogForwarder;

beforeEach(() => {
  vi.useFakeTimers();
  bridge.isConnected = false;
  bridge.handlers.clear();
  bridge.sendRaw.mockReset().mockReturnValue(true);
  for (const method of ['log', 'info', 'warn', 'error', 'debug'] as const) {
    vi.spyOn(console, method).mockImplementation(() => {});
  }
  forwarder = new LogForwarder();
});

afterEach(() => {
  forwarder.dispose();
  vi.restoreAllMocks();
  vi.useRealTimers();
});

const sentMessages = (call: number) =>
  bridge.sendRaw.mock.calls[call][0].payload.entries.map((entry: { message: string }) => entry.message);

describe('LogForwarder lifecycle', () => {
  it('starts once and releases its connection listener when disposed', () => {
    forwarder.start();
    forwarder.start();
    expect(bridge.handlers.size).toBe(1);
    forwarder.dispose();
    expect(bridge.handlers.size).toBe(0);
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

  it('schedules a batch only when logs arrive and leaves no idle flush interval', () => {
    forwarder.start();
    bridge.setConnected(true);
    expect(vi.getTimerCount()).toBe(0);
    console.log('one');
    console.log('two');
    expect(vi.getTimerCount()).toBe(1);
    vi.advanceTimersByTime(500);
    expect(bridge.sendRaw).toHaveBeenCalledOnce();
    expect(sentMessages(0)).toEqual(['one', 'two']);
    expect(vi.getTimerCount()).toBe(0);
    vi.advanceTimersByTime(60_000);
    expect(bridge.sendRaw).toHaveBeenCalledOnce();
  });

  it('bounds batches kept while disconnected and flushes the newest entries once connected', () => {
    forwarder.start();
    for (let i = 0; i < 600; i++) console.log(`line ${i}`);
    expect(vi.getTimerCount()).toBe(0);
    bridge.setConnected(true);
    const entries = sentMessages(0);
    expect(entries).toHaveLength(500);
    expect(entries[0]).toBe('line 100');
    expect(entries[499]).toBe('line 599');
  });
});
