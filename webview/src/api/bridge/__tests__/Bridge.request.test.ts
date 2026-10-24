import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Bridge } from '../Bridge';
import { IDLE_RECONNECT_STATUS, type Connector, type RawMessageHandler } from '../Connector';
import { MessageType } from '@/shared';

// Bridge pulls WebSocketConnector in at module scope; keep it away from the real token logic.
vi.mock('../authToken', () => ({ ensureAuthTokenReady: () => new Promise(() => {}), authSubprotocols: () => [], isRemoteBlocked: () => false }));

const DEFAULT_TIMEOUT_MS = 30_000;

let receive: RawMessageHandler;
let sent: IPCMessage[];
let isConnected: boolean;
let ensureReady: () => Promise<void>;
let sendImpl: (message: IPCMessage) => void;
let bridge: Bridge;

/** How many handlers are registered for [type]: the only way to see that waitFor really let go. */
const handlerCount = (type: string) =>
  (bridge as unknown as { handlers: Map<string, Set<unknown>> }).handlers.get(type)?.size ?? 0;

/** The request the bridge just sent (the stub connector records every frame). */
const lastSent = () => sent[sent.length - 1]!;

function ack(requestId: string, payload: Record<string, unknown> = {}) {
  receive({ type: MessageType.ACK, requestId, payload, timestamp: 0 });
}

beforeEach(() => {
  vi.useFakeTimers();
  for (const method of ['log', 'info', 'warn', 'error', 'debug'] as const) vi.spyOn(console, method).mockImplementation(() => {});
  sent = [];
  isConnected = true;
  ensureReady = async () => {};
  sendImpl = message => { sent.push(message); };
  const connector: Connector = {
    get isConnected() { return isConnected; },
    connect: async () => {}, disconnect: () => {},
    ensureReady: () => ensureReady(),
    send: message => sendImpl(message),
    onConnectionChange: () => () => {},
    onMessage: handler => { receive = handler; return () => {}; },
    reconnectStatus: IDLE_RECONNECT_STATUS, onReconnectStatusChange: () => () => {}, retryNow: () => {},
  };
  bridge = new Bridge(connector);
});

afterEach(() => {
  bridge.disconnect();
  vi.restoreAllMocks();
  vi.useRealTimers();
});

describe('Bridge.request - answering', () => {
  it('sends type, payload and a requestId, then resolves with the ACK payload matched by the top-level requestId', async () => {
    const pending = bridge.request<{ value: number }>(MessageType.GET_VERSION, { a: 1 });

    expect(sent).toHaveLength(1);
    expect(lastSent()).toMatchObject({ type: MessageType.GET_VERSION, payload: { a: 1 } });
    expect(typeof lastSent().requestId).toBe('string');
    expect(lastSent().requestId).not.toBe('');

    ack(lastSent().requestId!, { value: 42 });

    await expect(pending).resolves.toEqual({ value: 42 });
  });

  it('also matches an ACK that only carries the requestId inside its payload (Kotlin/legacy shape)', async () => {
    const pending = bridge.request(MessageType.GET_VERSION);
    const requestId = lastSent().requestId!;

    receive({ type: MessageType.ACK, payload: { requestId, value: 'legacy' }, timestamp: 0 });

    await expect(pending).resolves.toEqual({ requestId, value: 'legacy' });
  });

  it('keeps concurrent requests apart: each ACK settles only its own request', async () => {
    const first = bridge.request(MessageType.GET_VERSION);
    const second = bridge.request(MessageType.GET_VERSION);
    const [firstId, secondId] = sent.map(message => message.requestId!);
    expect(firstId).not.toBe(secondId);

    ack(secondId, { which: 'second' });
    await expect(second).resolves.toMatchObject({ which: 'second' });

    let firstSettled = false;
    void first.then(() => { firstSettled = true; }, () => { firstSettled = true; });
    await vi.advanceTimersByTimeAsync(0);
    expect(firstSettled).toBe(false);

    ack(firstId, { which: 'first' });
    await expect(first).resolves.toMatchObject({ which: 'first' });
  });

  it('ignores an ACK for a request nobody is waiting on', () => {
    expect(() => ack('never-sent', { value: 1 })).not.toThrow();
    expect(() => receive({ type: MessageType.ACK, payload: {}, timestamp: 0 })).not.toThrow();
  });

  it('never hands ACK frames to type subscribers', async () => {
    const subscriber = vi.fn();
    bridge.subscribe(MessageType.ACK, subscriber);
    const pending = bridge.request(MessageType.GET_VERSION);

    ack(lastSent().requestId!);
    await pending;

    expect(subscriber).not.toHaveBeenCalled();
  });
});

describe('Bridge.request - timeout', () => {
  it('rejects after the default 30 s and leaves no timer behind', async () => {
    const pending = bridge.request(MessageType.GET_VERSION);
    const outcome = expect(pending).rejects.toThrow(/timed out/i);

    await vi.advanceTimersByTimeAsync(DEFAULT_TIMEOUT_MS - 1);
    expect(vi.getTimerCount()).toBe(1);

    await vi.advanceTimersByTimeAsync(1);
    await outcome;
    expect(vi.getTimerCount()).toBe(0);
  });

  it('names the request type in the timeout error', async () => {
    const pending = bridge.request(MessageType.GET_VERSION);
    const outcome = expect(pending).rejects.toThrow(`(${MessageType.GET_VERSION}) timed out`);

    await vi.advanceTimersByTimeAsync(DEFAULT_TIMEOUT_MS);

    await outcome;
  });

  it('ignores a late ACK after the timeout: no throw, nothing delivered to subscribers', async () => {
    const subscriber = vi.fn();
    bridge.subscribe(MessageType.ACK, subscriber);
    const pending = bridge.request(MessageType.GET_VERSION);
    const requestId = lastSent().requestId!;
    const outcome = expect(pending).rejects.toThrow(/timed out/i);

    await vi.advanceTimersByTimeAsync(DEFAULT_TIMEOUT_MS);
    await outcome;

    expect(() => ack(requestId, { value: 'too late' })).not.toThrow();
    expect(subscriber).not.toHaveBeenCalled();
    // Still rejected: the late answer did not resurrect the promise.
    await expect(pending).rejects.toThrow(/timed out/i);
  });

  it('honours options.timeout instead of the default', async () => {
    const pending = bridge.request(MessageType.GET_VERSION, {}, { timeout: 50 });
    const outcome = expect(pending).rejects.toThrow(/timed out/i);

    await vi.advanceTimersByTimeAsync(49);
    expect(vi.getTimerCount()).toBe(1);

    await vi.advanceTimersByTimeAsync(1);
    await outcome;
  });

  it('lets a long options.timeout outlive the default window', async () => {
    const pending = bridge.request(MessageType.GET_VERSION, {}, { timeout: 120_000 });
    let settled = false;
    void pending.then(() => { settled = true; }, () => { settled = true; });

    await vi.advanceTimersByTimeAsync(DEFAULT_TIMEOUT_MS + 1_000);
    expect(settled).toBe(false);

    ack(lastSent().requestId!, { ok: true });
    await expect(pending).resolves.toMatchObject({ ok: true });
  });

  it('clears the timeout when the ACK arrives in time', async () => {
    const pending = bridge.request(MessageType.GET_VERSION);
    expect(vi.getTimerCount()).toBe(1);

    ack(lastSent().requestId!);
    await pending;

    expect(vi.getTimerCount()).toBe(0);
  });
});

describe('Bridge.request - while the connection is down', () => {
  it('waits for ensureReady and sends exactly once afterwards', async () => {
    isConnected = false;
    let becomeReady!: () => void;
    ensureReady = () => new Promise<void>(resolve => { becomeReady = resolve; });

    const pending = bridge.request(MessageType.GET_VERSION, { a: 1 });
    await vi.advanceTimersByTimeAsync(0);
    expect(sent).toHaveLength(0);
    // The request timeout only starts once the frame is on the wire.
    expect(vi.getTimerCount()).toBe(0);

    isConnected = true;
    becomeReady();
    await vi.advanceTimersByTimeAsync(0);

    expect(sent).toHaveLength(1);
    expect(lastSent()).toMatchObject({ type: MessageType.GET_VERSION, payload: { a: 1 } });
    ack(lastSent().requestId!, { done: true });
    await expect(pending).resolves.toMatchObject({ done: true });
    expect(sent).toHaveLength(1);
  });

  it('rejects with "No bridge available" when the connection never becomes ready, and sends nothing', async () => {
    isConnected = false;
    ensureReady = () => Promise.reject(new Error('WebSocket connection timeout'));

    await expect(bridge.request(MessageType.GET_VERSION)).rejects.toThrow('No bridge available');

    expect(sent).toHaveLength(0);
    expect(vi.getTimerCount()).toBe(0);
  });
});

describe('Bridge.request - send failures and teardown', () => {
  it('rejects with the original error, records lastError and leaves no pending request behind', async () => {
    const failure = new Error('WebSocket is not connected');
    sendImpl = () => { throw failure; };

    await expect(bridge.request(MessageType.GET_VERSION)).rejects.toBe(failure);

    expect(bridge.lastError).toBe(failure);
    expect(vi.getTimerCount()).toBe(0);
  });

  it('wraps a non-Error throw for lastError but rejects with what was thrown', async () => {
    sendImpl = () => { throw 'socket closing'; };

    await expect(bridge.request(MessageType.GET_VERSION)).rejects.toBe('socket closing');

    expect(bridge.lastError).toBeInstanceOf(Error);
    expect(bridge.lastError?.message).toBe('socket closing');
  });

  it('rejects every pending request with "Bridge disconnected" and clears their timers', async () => {
    const first = bridge.request(MessageType.GET_VERSION);
    const second = bridge.request(MessageType.GET_VERSION, {}, { timeout: 500 });
    const outcomes = [
      expect(first).rejects.toThrow('Bridge disconnected'),
      expect(second).rejects.toThrow('Bridge disconnected'),
    ];
    expect(vi.getTimerCount()).toBe(2);
    const secondId = lastSent().requestId!;

    bridge.disconnect();

    await Promise.all(outcomes);
    expect(vi.getTimerCount()).toBe(0);
    // An answer that arrives after the teardown has nobody to settle.
    expect(() => ack(secondId)).not.toThrow();
  });
});

describe('Bridge.waitFor', () => {
  it('resolves with the first matching payload and unsubscribes', async () => {
    const waiting = bridge.waitFor<{ n: number }>(MessageType.IDE_ROOT);
    expect(handlerCount(MessageType.IDE_ROOT)).toBe(1);

    receive({ type: MessageType.IDE_ROOT, payload: { n: 1 }, timestamp: 0 });
    receive({ type: MessageType.IDE_ROOT, payload: { n: 2 }, timestamp: 0 });

    await expect(waiting).resolves.toEqual({ n: 1 });
    expect(handlerCount(MessageType.IDE_ROOT)).toBe(0);
    expect(vi.getTimerCount()).toBe(0);
  });

  it('ignores messages of other types', async () => {
    const waiting = bridge.waitFor<{ n: number }>(MessageType.IDE_ROOT);
    let settled = false;
    void waiting.then(() => { settled = true; }, () => { settled = true; });

    receive({ type: MessageType.CLI_EVENT, payload: { n: 9 }, timestamp: 0 });
    await vi.advanceTimersByTimeAsync(0);
    expect(settled).toBe(false);

    receive({ type: MessageType.IDE_ROOT, payload: { n: 1 }, timestamp: 0 });
    await expect(waiting).resolves.toEqual({ n: 1 });
  });

  it('rejects on timeout and unsubscribes, so nothing leaks', async () => {
    const waiting = bridge.waitFor(MessageType.IDE_ROOT, 100);
    const outcome = expect(waiting).rejects.toThrow(`Timeout waiting for ${MessageType.IDE_ROOT}`);
    expect(handlerCount(MessageType.IDE_ROOT)).toBe(1);

    await vi.advanceTimersByTimeAsync(99);
    expect(handlerCount(MessageType.IDE_ROOT)).toBe(1);
    await vi.advanceTimersByTimeAsync(1);

    await outcome;
    expect(handlerCount(MessageType.IDE_ROOT)).toBe(0);
  });
});

describe('Bridge.subscribe', () => {
  it('keeps delivering to the other handlers when one of them throws', () => {
    const before = vi.fn();
    const after = vi.fn();
    bridge.subscribe(MessageType.IDE_ROOT, before);
    bridge.subscribe(MessageType.IDE_ROOT, () => { throw new Error('handler bug'); });
    bridge.subscribe(MessageType.IDE_ROOT, after);

    expect(() => receive({ type: MessageType.IDE_ROOT, payload: { n: 1 }, timestamp: 0 })).not.toThrow();

    expect(before).toHaveBeenCalledOnce();
    expect(after).toHaveBeenCalledOnce();
  });

  it('stops delivering after unsubscribe and leaves other subscribers alone', () => {
    const kept = vi.fn();
    const dropped = vi.fn();
    bridge.subscribe(MessageType.IDE_ROOT, kept);
    const unsubscribe = bridge.subscribe(MessageType.IDE_ROOT, dropped);

    unsubscribe();
    receive({ type: MessageType.IDE_ROOT, payload: {}, timestamp: 0 });

    expect(dropped).not.toHaveBeenCalled();
    expect(kept).toHaveBeenCalledOnce();
  });

  it('delivers an unaddressed message unchanged (same payload object)', () => {
    const handler = vi.fn();
    bridge.subscribe(MessageType.IDE_ROOT, handler);
    const payload = { ideRoot: '/proj' };

    receive({ type: MessageType.IDE_ROOT, payload, timestamp: 7 });

    expect(handler.mock.calls[0]![0].payload).toBe(payload);
  });
});
