import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Bridge, DIALOG_REQUEST_TIMEOUT_MS, INSTALL_REQUEST_TIMEOUT_MS } from '../Bridge';
import { IDLE_RECONNECT_STATUS, type Connector, type RawMessageHandler } from '../Connector';
import { MessageType } from '@/shared';
vi.mock('../authToken', () => ({ ensureAuthTokenReady: () => new Promise(() => {}), authSubprotocols: () => [], isRemoteBlocked: () => false }));

let receive: RawMessageHandler;
let bridge: Bridge;
let sent: IPCMessage[];

beforeEach(() => {
  for (const method of ['log', 'info', 'warn', 'error', 'debug'] as const) vi.spyOn(console, method).mockImplementation(() => {});
  sent = [];
  const connector: Connector = {
    isConnected: true, connect: async () => {}, ensureReady: async () => {}, disconnect: () => {},
    send: message => { sent.push(message); }, onConnectionChange: () => () => {},
    onMessage: handler => { receive = handler; return () => {}; },
    reconnectStatus: IDLE_RECONNECT_STATUS, onReconnectStatusChange: () => () => {}, retryNow: () => {},
  };
  bridge = new Bridge(connector);
});

afterEach(() => { bridge.disconnect(); vi.useRealTimers(); vi.restoreAllMocks(); });

/** The one request the test just made: the ACK/ERROR must come back carrying its id. */
function lastRequestId(): string {
  return sent[sent.length - 1]!.requestId as string;
}

/**
 * The backend answers a request with ACK on success and ERROR on failure. Before
 * this, the Bridge only matched an ERROR whose id sat on the envelope, so an ERROR
 * addressed through `payload.requestId` — or one the backend sent with a message —
 * fell through to subscribers and the caller waited out its full timeout.
 */
describe('Bridge rejects a request answered with ERROR', () => {
  it('matches an ERROR whose requestId is on the envelope and rejects with payload.error', async () => {
    const response = bridge.request(MessageType.OPEN_FOLDER_DIALOG, {});
    receive({ type: MessageType.ERROR, requestId: lastRequestId(), payload: { error: 'No RPC client connected' }, timestamp: 0 });

    await expect(response).rejects.toThrow('No RPC client connected');
  });

  it('matches an ERROR addressed only through payload.requestId', async () => {
    const response = bridge.request(MessageType.OPEN_FOLDER_DIALOG, {});
    receive({ type: MessageType.ERROR, payload: { requestId: lastRequestId(), error: 'boom' }, timestamp: 0 });

    await expect(response).rejects.toThrow('boom');
  });

  it('falls back to payload.message when the ERROR carries no payload.error', async () => {
    const response = bridge.request(MessageType.OPEN_FOLDER_DIALOG, {});
    receive({ type: MessageType.ERROR, requestId: lastRequestId(), payload: { message: 'legacy wording' }, timestamp: 0 });

    await expect(response).rejects.toThrow('legacy wording');
  });

  it('says "Unknown error" when the ERROR carries no text at all', async () => {
    const response = bridge.request(MessageType.OPEN_FOLDER_DIALOG, {});
    receive({ type: MessageType.ERROR, requestId: lastRequestId(), payload: {}, timestamp: 0 });

    await expect(response).rejects.toThrow('Unknown error');
  });

  it('clears the request timer so a settled request cannot time out later', async () => {
    vi.useFakeTimers();
    const response = bridge.request(MessageType.OPEN_FOLDER_DIALOG, {}, { timeout: 1000 });
    const assertion = expect(response).rejects.toThrow('refused');
    receive({ type: MessageType.ERROR, requestId: lastRequestId(), payload: { error: 'refused' }, timestamp: 0 });
    await assertion;

    expect(vi.getTimerCount()).toBe(0);
  });

  it('only rejects the request the ERROR names', async () => {
    const first = bridge.request(MessageType.GET_PROJECTS, {});
    const firstId = lastRequestId();
    const second = bridge.request(MessageType.OPEN_FOLDER_DIALOG, {});
    const secondId = lastRequestId();

    receive({ type: MessageType.ERROR, requestId: secondId, payload: { error: 'second failed' }, timestamp: 0 });
    await expect(second).rejects.toThrow('second failed');

    receive({ type: MessageType.ACK, requestId: firstId, payload: { requestId: firstId, ok: true }, timestamp: 0 });
    await expect(first).resolves.toEqual({ requestId: firstId, ok: true });
  });
});

describe('Bridge ERROR routing to subscribers', () => {
  it('swallows an ERROR addressed to an unknown requestId instead of delivering it to subscribers', () => {
    const errors: IPCMessage[] = [];
    bridge.subscribe(MessageType.ERROR, message => errors.push(message));

    receive({ type: MessageType.ERROR, requestId: 'already-timed-out', payload: { error: 'late' }, timestamp: 0 });
    receive({ type: MessageType.ERROR, payload: { requestId: 'also-gone', error: 'late' }, timestamp: 0 });

    expect(errors).toHaveLength(0);
  });

  it('does not deliver an ERROR that answered a request to subscribers either', async () => {
    const errors: IPCMessage[] = [];
    bridge.subscribe(MessageType.ERROR, message => errors.push(message));
    const response = bridge.request(MessageType.OPEN_FOLDER_DIALOG, {});
    receive({ type: MessageType.ERROR, requestId: lastRequestId(), payload: { error: 'x' }, timestamp: 0 });
    await response.catch(() => {});

    expect(errors).toHaveLength(0);
  });

  it('still delivers an ERROR with no requestId to subscribers', () => {
    const errors: IPCMessage[] = [];
    bridge.subscribe(MessageType.ERROR, message => errors.push(message));
    const message = { type: MessageType.ERROR, payload: { message: 'not tied to a request' }, timestamp: 0 };

    receive(message);

    expect(errors).toEqual([message]);
  });
});

describe('Bridge ACK matching is unchanged', () => {
  it('resolves with the ACK payload when the id is on the envelope', async () => {
    const response = bridge.request(MessageType.OPEN_FOLDER_DIALOG, {});
    receive({ type: MessageType.ACK, requestId: lastRequestId(), payload: { path: '/picked' }, timestamp: 0 });

    await expect(response).resolves.toEqual({ path: '/picked' });
  });

  it('resolves with the ACK payload when the id is only in payload.requestId', async () => {
    const response = bridge.request(MessageType.PICK_FILES, {});
    const requestId = lastRequestId();
    receive({ type: MessageType.ACK, payload: { requestId, paths: [] }, timestamp: 0 });

    await expect(response).resolves.toEqual({ requestId, paths: [] });
  });
});

/**
 * Native pickers wait on the user. The backend gives a dialog 10 minutes; the webview
 * must wait longer so the backend answers first and the user sees the real result, not
 * a client-side timeout.
 */
describe('dialog request timeout', () => {
  it('outlasts the backend dialog budget and every other long-running request', () => {
    expect(DIALOG_REQUEST_TIMEOUT_MS).toBe(11 * 60_000);
    expect(DIALOG_REQUEST_TIMEOUT_MS).toBeGreaterThan(10 * 60_000);
    expect(DIALOG_REQUEST_TIMEOUT_MS).toBeGreaterThan(INSTALL_REQUEST_TIMEOUT_MS);
  });

  it('keeps a request pending past the 30 s default when given the dialog timeout', async () => {
    vi.useFakeTimers();
    let settled = false;
    const response = bridge.request(MessageType.OPEN_FOLDER_DIALOG, {}, { timeout: DIALOG_REQUEST_TIMEOUT_MS });
    response.then(() => { settled = true; }, () => { settled = true; });

    await vi.advanceTimersByTimeAsync(5 * 60_000);
    expect(settled).toBe(false);

    receive({ type: MessageType.ACK, requestId: lastRequestId(), payload: { path: '/slow-user' }, timestamp: 0 });
    await expect(response).resolves.toEqual({ path: '/slow-user' });
  });

  it('times out at the dialog limit when nobody answers', async () => {
    vi.useFakeTimers();
    const response = bridge.request(MessageType.OPEN_FOLDER_DIALOG, {}, { timeout: DIALOG_REQUEST_TIMEOUT_MS });
    const assertion = expect(response).rejects.toThrow(/OPEN_FOLDER_DIALOG\) timed out/);

    await vi.advanceTimersByTimeAsync(DIALOG_REQUEST_TIMEOUT_MS);
    await assertion;
  });
});
