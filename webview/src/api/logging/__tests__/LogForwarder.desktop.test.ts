import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';
import { _resetRuntimeCache } from '@/config/environment';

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

const markers = () => window as unknown as { __TAURI_INTERNALS__?: unknown };
let forwarder: LogForwarder | null = null;
let webSocket: ReturnType<typeof vi.fn>;

beforeEach(() => {
  vi.useFakeTimers();
  // Silence the console the forwarder wraps, before it wraps it.
  for (const method of ['log', 'info', 'warn', 'error', 'debug'] as const) {
    vi.spyOn(console, method).mockImplementation(() => {});
  }
  bridge.isConnected = false;
  bridge.handlers.clear();
  bridge.sendRaw.mockReset().mockReturnValue(true);
  webSocket = vi.fn();
  vi.stubGlobal('WebSocket', webSocket);
  markers().__TAURI_INTERNALS__ = {};
  _resetRuntimeCache();
});

afterEach(() => {
  forwarder?.dispose();
  forwarder = null;
  delete markers().__TAURI_INTERNALS__;
  _resetRuntimeCache();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

function start(): LogForwarder {
  forwarder = new LogForwarder();
  forwarder.start();
  return forwarder;
}

describe('LogForwarder in the desktop app', () => {
  it('sends a batch as LOG_BATCH through the bridge, with the entries under payload', () => {
    bridge.isConnected = true;
    start();

    console.log('hello', { a: 1 });
    expect(bridge.sendRaw).not.toHaveBeenCalled();
    vi.advanceTimersByTime(600);

    expect(bridge.sendRaw).toHaveBeenCalledTimes(1);
    const message = bridge.sendRaw.mock.calls[0][0];
    expect(message.type).toBe(MessageType.LOG_BATCH);
    expect(message.timestamp).toEqual(expect.any(Number));
    expect(message.payload.entries).toHaveLength(1);
    expect(message.payload.entries[0]).toMatchObject({ level: 'log', source: 'webview', message: 'hello {"a":1}' });
  });

  it('opens no /logs socket', () => {
    bridge.isConnected = true;
    start();
    console.log('x');
    vi.advanceTimersByTime(60_000);

    expect(webSocket).not.toHaveBeenCalled();
  });

  it('keeps what is logged before the IPC connection is up and sends it the moment it is', () => {
    start();

    console.log('early');
    vi.advanceTimersByTime(5_000);
    expect(bridge.sendRaw).not.toHaveBeenCalled();

    bridge.setConnected(true);

    expect(bridge.sendRaw).toHaveBeenCalledTimes(1);
    expect(bridge.sendRaw.mock.calls[0][0].payload.entries.map((e: { message: string }) => e.message)).toEqual(['early']);
  });

  it('a send the bridge refuses does not make the forwarder log, flush and fail again forever', () => {
    bridge.isConnected = true;
    bridge.sendRaw.mockImplementation(() => {
      console.warn('[Bridge] sendRaw failed'); // what Bridge.sendRaw does when the connector throws
      return false;
    });
    start();

    console.log('a');
    vi.advanceTimersByTime(30_000);

    expect(bridge.sendRaw).toHaveBeenCalledTimes(1);
  });

  describe('when the IPC command rejects after the batch was handed over', () => {
    /**
     * What TauriConnector.send does: `invoke(...).catch(...)` warns from a promise callback, i.e. after
     * `sendRaw` returned true and after the forwarder cleared its own re-entrancy guard.
     */
    function failAsynchronously(): void {
      bridge.sendRaw.mockImplementation((message: { type: string }) => {
        void Promise.resolve().then(() => console.warn('[TauriConnector] IPC command failed:', message.type, 'boom'));
        return true;
      });
    }

    const sentMessages = () =>
      bridge.sendRaw.mock.calls.flatMap((call) => call[0].payload.entries.map((e: { message: string }) => e.message));

    it('does not queue the failure report as a log line, so a failing IPC does not log, flush and fail every interval', async () => {
      bridge.isConnected = true;
      failAsynchronously();
      start();

      console.log('a');
      await vi.advanceTimersByTimeAsync(60_000);

      // The report of the failed batch was not buffered, so nothing triggered a second flush.
      expect(bridge.sendRaw).toHaveBeenCalledTimes(1);
      expect(sentMessages()).toEqual(['a']);
    });

    it('never sends the transport failure reports in a later batch either', async () => {
      bridge.isConnected = true;
      failAsynchronously();
      start();

      console.log('a');
      await vi.advanceTimersByTimeAsync(2_000);
      console.log('b');
      await vi.advanceTimersByTimeAsync(10_000);

      expect(sentMessages()).toEqual(['a', 'b']);
    });

    it('backs off while the app keeps logging: a few batches a minute, not two a second', async () => {
      bridge.isConnected = true;
      failAsynchronously();
      start();

      // A line every 100 ms for a minute: without the backoff that is one batch every 500 ms (~120).
      for (let elapsed = 0; elapsed < 60_000; elapsed += 100) {
        console.log(`line ${elapsed}`);
        await vi.advanceTimersByTimeAsync(100);
      }

      const batches = bridge.sendRaw.mock.calls.length;
      expect(batches).toBeGreaterThanOrEqual(4);
      expect(batches).toBeLessThanOrEqual(8);
      expect(sentMessages().some((m: string) => m.includes('[TauriConnector]'))).toBe(false);
    });

    it('keeps what was logged during the backoff and sends it in the next batch', async () => {
      bridge.isConnected = true;
      failAsynchronously();
      start();

      console.log('first');
      await vi.advanceTimersByTimeAsync(600); // batch 1 goes at 500 ms and fails: the next waits ~1 s
      console.log('during backoff');
      await vi.advanceTimersByTimeAsync(300);
      expect(bridge.sendRaw).toHaveBeenCalledTimes(1);

      await vi.advanceTimersByTimeAsync(2_000);
      expect(bridge.sendRaw).toHaveBeenCalledTimes(2);
      expect(bridge.sendRaw.mock.calls[1][0].payload.entries.map((e: { message: string }) => e.message)).toEqual([
        'during backoff',
      ]);
    });

    it('goes back to the normal interval as soon as a batch gets through', async () => {
      bridge.isConnected = true;
      let failures = 1;
      bridge.sendRaw.mockImplementation((message: { type: string }) => {
        if (failures-- > 0) {
          void Promise.resolve().then(() => console.warn('[TauriConnector] IPC command failed:', message.type, 'boom'));
        }
        return true;
      });
      start();

      console.log('x'); // batch 1 at 500 ms, fails; retry no earlier than ~1.5 s
      await vi.advanceTimersByTimeAsync(600);
      console.log('y');
      await vi.advanceTimersByTimeAsync(1_000); // batch 2 at 1.5 s, delivered
      expect(bridge.sendRaw).toHaveBeenCalledTimes(2);

      // From here on a line goes out 500 ms later again, batch after batch.
      for (const line of ['z', 'w']) {
        console.log(line);
        await vi.advanceTimersByTimeAsync(600);
      }
      expect(bridge.sendRaw).toHaveBeenCalledTimes(4);
    });
  });

  it('stops listening for the connection, and sends nothing more, once disposed', () => {
    const instance = start();

    instance.dispose();
    console.log('late');
    bridge.setConnected(true);
    vi.advanceTimersByTime(5_000);

    expect(bridge.handlers.size).toBe(0);
    expect(bridge.sendRaw).not.toHaveBeenCalled();
  });
});
