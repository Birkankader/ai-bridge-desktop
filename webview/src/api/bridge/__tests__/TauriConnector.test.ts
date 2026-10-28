import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';

// @tauri-apps/api is mocked at the two modules the connector uses. `listen` is the one on the
// current WEBVIEW WINDOW (not the global one): a push meant for another window must not reach this one.
const tauri = vi.hoisted(() => {
  const state = {
    handler: null as null | ((event: { payload: unknown }) => void),
    listenedEvents: [] as string[],
    unlisten: vi.fn(),
    invoke: vi.fn(),
    listen: vi.fn(),
  };
  state.listen.mockImplementation(async (event: string, handler: (event: { payload: unknown }) => void) => {
    state.listenedEvents.push(event);
    state.handler = handler;
    return state.unlisten;
  });
  return state;
});
vi.mock('@tauri-apps/api/core', () => ({ invoke: tauri.invoke }));
vi.mock('@tauri-apps/api/webviewWindow', () => ({
  getCurrentWebviewWindow: () => ({ label: 'main', listen: tauri.listen }),
}));

import { TauriConnector, TAURI_IPC_COMMAND, TAURI_PUSH_EVENT } from '../TauriConnector';
import { Bridge, getBridge, resetBridge } from '../Bridge';
import { _resetRuntimeCache } from '../../../config/environment';

/** What the Rust host does: emit one envelope on `ipc-push`. */
function push(message: unknown): void {
  if (!tauri.handler) throw new Error('nothing is listening on ipc-push');
  tauri.handler({ payload: message });
}

function envelope(type: string, extra: Partial<IPCMessage> = {}): IPCMessage {
  return { type, timestamp: 1, ...extra };
}

/** The envelopes the UI has sent through the `ipc_message` command, in order. */
function sent(): IPCMessage[] {
  return tauri.invoke.mock.calls.map(([, args]) => (args as { message: IPCMessage }).message);
}

beforeEach(() => {
  tauri.handler = null;
  tauri.listenedEvents = [];
  tauri.unlisten.mockReset();
  tauri.invoke.mockReset().mockResolvedValue(undefined);
  tauri.listen.mockClear();
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe('TauriConnector', () => {
  it('registers the ipc-push listener on the current webview window, then announces the client, then resolves', async () => {
    const connector = new TauriConnector();

    await connector.connect();

    expect(tauri.listenedEvents).toEqual([TAURI_PUSH_EVENT]);
    expect(connector.isConnected).toBe(true);
    expect(tauri.invoke).toHaveBeenCalledTimes(1);
    const [command, args] = tauri.invoke.mock.calls[0];
    expect(command).toBe(TAURI_IPC_COMMAND);
    expect(args).toEqual({
      message: { type: MessageType.CLIENT_INFO, payload: { userAgent: navigator.userAgent }, timestamp: expect.any(Number) },
    });
    // The listener first: whatever the host answers to CLIENT_INFO must find somebody listening.
    expect(tauri.listen.mock.invocationCallOrder[0]).toBeLessThan(tauri.invoke.mock.invocationCallOrder[0]);
  });

  it('uses the names the host agreed on', () => {
    expect(TAURI_IPC_COMMAND).toBe('ipc_message');
    expect(TAURI_PUSH_EVENT).toBe('ipc-push');
  });

  it('shares one attempt between concurrent and later connect() calls', async () => {
    const connector = new TauriConnector();

    await Promise.all([connector.connect(), connector.connect()]);
    await connector.connect();

    expect(tauri.listen).toHaveBeenCalledTimes(1);
    expect(sent()).toHaveLength(1);
  });

  it('reports the connection to its handlers', async () => {
    const connector = new TauriConnector();
    const changes: boolean[] = [];
    connector.onConnectionChange((connected) => changes.push(connected));

    await connector.connect();
    connector.disconnect();

    expect(changes).toEqual([true, false]);
    expect(connector.isConnected).toBe(false);
  });

  it('send() invokes ipc_message with the envelope as it is', async () => {
    const connector = new TauriConnector();
    await connector.connect();
    tauri.invoke.mockClear();
    const message = envelope(MessageType.GET_SETTINGS, { requestId: 'r1', payload: { workingDir: '/p' } });

    connector.send(message);

    expect(tauri.invoke).toHaveBeenCalledWith(TAURI_IPC_COMMAND, { message });
  });

  it('send() throws while not connected, and nothing is invoked', () => {
    const connector = new TauriConnector();

    expect(() => connector.send(envelope(MessageType.GET_SETTINGS))).toThrow(/not connected/);
    expect(tauri.invoke).not.toHaveBeenCalled();
  });

  it('hands every pushed envelope to the message handlers, unedited', async () => {
    const connector = new TauriConnector();
    const first = vi.fn();
    const second = vi.fn();
    connector.onMessage(first);
    const unsubscribeSecond = connector.onMessage(second);
    await connector.connect();
    const message = envelope(MessageType.CLI_EVENT, { sessionId: 's1', payload: { type: 'assistant', nested: { a: [1, 2] } } });

    push(message);
    unsubscribeSecond();
    push(envelope(MessageType.ACK, { requestId: 'r' }));

    expect(first).toHaveBeenCalledTimes(2);
    expect(first.mock.calls[0][0]).toBe(message);
    expect(second).toHaveBeenCalledTimes(1);
  });

  it('accepts a push serialized as JSON text, and drops what is not an envelope', async () => {
    const connector = new TauriConnector();
    const handler = vi.fn();
    connector.onMessage(handler);
    await connector.connect();
    const consoleError = vi.spyOn(console, 'error').mockImplementation(() => {});

    push(JSON.stringify(envelope(MessageType.ACK, { requestId: 'r' })));
    push('{not json');
    push({ no: 'type' });
    push(null);

    expect(handler).toHaveBeenCalledTimes(1);
    expect(handler.mock.calls[0][0]).toMatchObject({ type: MessageType.ACK, requestId: 'r' });
    expect(consoleError).toHaveBeenCalledTimes(3);
  });

  it('keeps delivering when one handler throws', async () => {
    const connector = new TauriConnector();
    const after = vi.fn();
    connector.onMessage(() => {
      throw new Error('boom');
    });
    connector.onMessage(after);
    await connector.connect();
    vi.spyOn(console, 'error').mockImplementation(() => {});

    push(envelope(MessageType.ACK));

    expect(after).toHaveBeenCalledTimes(1);
  });

  it('has no reconnect: it registers one listener and registers nothing after a disconnect', async () => {
    const connector = new TauriConnector();

    await connector.connect();
    connector.disconnect();

    expect(tauri.listen).toHaveBeenCalledTimes(1);
  });

  it('disconnect() removes the listener and stops delivery', async () => {
    const connector = new TauriConnector();
    await connector.connect();

    connector.disconnect();

    expect(tauri.unlisten).toHaveBeenCalledTimes(1);
    expect(() => connector.send(envelope(MessageType.GET_SETTINGS))).toThrow();
  });

  it('can connect again after disconnect()', async () => {
    const connector = new TauriConnector();
    await connector.connect();
    connector.disconnect();

    await connector.connect();

    expect(connector.isConnected).toBe(true);
    expect(tauri.listen).toHaveBeenCalledTimes(2);
  });

  it('a disconnect while the listener is still being registered removes it and fails the connect', async () => {
    let finishRegistration: (unlisten: () => void) => void = () => {};
    tauri.listen.mockImplementationOnce(
      () => new Promise((resolve) => { finishRegistration = resolve; }),
    );
    const connector = new TauriConnector();

    const connecting = connector.connect();
    connector.disconnect();
    finishRegistration(tauri.unlisten);

    await expect(connecting).rejects.toThrow(/disconnected/);
    expect(tauri.unlisten).toHaveBeenCalledTimes(1);
    expect(connector.isConnected).toBe(false);
  });

  it('ensureReady() starts the connection, and rejects after disconnect()', async () => {
    const connector = new TauriConnector();

    await connector.ensureReady();
    expect(connector.isConnected).toBe(true);

    connector.disconnect();
    await expect(connector.ensureReady()).rejects.toThrow(/disconnected/);
  });

  it('a failed registration rejects connect(), and a later connect() tries again', async () => {
    tauri.listen.mockRejectedValueOnce(new Error('no window'));
    const connector = new TauriConnector();

    await expect(connector.connect()).rejects.toThrow('no window');
    expect(connector.isConnected).toBe(false);

    await connector.connect();
    expect(connector.isConnected).toBe(true);
  });

  describe('when the ipc_message command itself fails', () => {
    it('answers a request with the ERROR the host would have sent, instead of leaving it to time out', async () => {
      const connector = new TauriConnector();
      const received = vi.fn();
      await connector.connect();
      connector.onMessage(received);
      tauri.invoke.mockRejectedValueOnce('window is gone');

      connector.send(envelope(MessageType.GET_SETTINGS, { requestId: 'r9' }));
      await Promise.resolve();
      await Promise.resolve();

      expect(received).toHaveBeenCalledWith(
        expect.objectContaining({ type: MessageType.ERROR, requestId: 'r9', payload: { error: 'window is gone' } }),
      );
    });

    it('only logs when the message was not a request', async () => {
      const connector = new TauriConnector();
      const received = vi.fn();
      await connector.connect();
      connector.onMessage(received);
      const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
      tauri.invoke.mockRejectedValueOnce(new Error('denied'));

      connector.send(envelope(MessageType.PANEL_FOCUSED));
      await Promise.resolve();
      await Promise.resolve();

      expect(received).not.toHaveBeenCalled();
      expect(warn).toHaveBeenCalled();
    });
  });
});

describe('TauriConnector under Bridge (request/response over IPC)', () => {
  async function connectedBridge(): Promise<Bridge> {
    const bridge = new Bridge(new TauriConnector());
    await bridge.connect();
    tauri.invoke.mockClear();
    return bridge;
  }

  it('sends a request through ipc_message and resolves it with the ACK matched by requestId', async () => {
    const bridge = await connectedBridge();

    const pending = bridge.request<{ settings: { a: number } }>(MessageType.GET_SETTINGS, { workingDir: '/p' });
    const [request] = sent();
    expect(request).toMatchObject({ type: MessageType.GET_SETTINGS, payload: { workingDir: '/p' } });
    expect(request.requestId).toEqual(expect.any(String));

    push(envelope(MessageType.ACK, { requestId: request.requestId, payload: { settings: { a: 1 } } }));

    await expect(pending).resolves.toEqual({ settings: { a: 1 } });
  });

  it('rejects a request with the host ERROR that names it', async () => {
    const bridge = await connectedBridge();

    const pending = bridge.request(MessageType.GET_SETTINGS);
    const [request] = sent();
    push(envelope(MessageType.ERROR, { requestId: request.requestId, payload: { error: 'unreadable settings.js' } }));

    await expect(pending).rejects.toThrow('unreadable settings.js');
  });

  it('rejects a request at once when the command fails', async () => {
    const bridge = await connectedBridge();
    tauri.invoke.mockRejectedValueOnce(new Error('command not allowed'));
    vi.spyOn(console, 'error').mockImplementation(() => {});

    await expect(bridge.request(MessageType.GET_SETTINGS)).rejects.toThrow('command not allowed');
  });

  it('matches two requests in flight to their own answers, whatever order they come back in', async () => {
    const bridge = await connectedBridge();

    const a = bridge.request(MessageType.GET_VERSION);
    const b = bridge.request(MessageType.GET_SETTINGS);
    const [first, second] = sent();
    push(envelope(MessageType.ACK, { requestId: second.requestId, payload: { which: 'b' } }));
    push(envelope(MessageType.ACK, { requestId: first.requestId, payload: { which: 'a' } }));

    await expect(a).resolves.toEqual({ which: 'a' });
    await expect(b).resolves.toEqual({ which: 'b' });
  });

  it('delivers unsolicited pushes to the subscribers of their type only', async () => {
    const bridge = await connectedBridge();
    const cliEvents = vi.fn();
    const other = vi.fn();
    bridge.subscribe(MessageType.CLI_EVENT, cliEvents);
    bridge.subscribe(MessageType.SESSIONS_UPDATED, other);
    const message = envelope(MessageType.CLI_EVENT, { sessionId: 's1', payload: { type: 'result' } });

    push(message);

    expect(cliEvents).toHaveBeenCalledWith(message);
    expect(other).not.toHaveBeenCalled();
  });

  it('a request made before the connection is up waits for it, then goes out', async () => {
    const bridge = new Bridge(new TauriConnector());

    const pending = bridge.request(MessageType.GET_VERSION);
    await vi.waitFor(() => expect(sent().some((m) => m.type === MessageType.GET_VERSION)).toBe(true));
    const request = sent().find((m) => m.type === MessageType.GET_VERSION)!;
    push(envelope(MessageType.ACK, { requestId: request.requestId, payload: { version: '0.13' } }));

    await expect(pending).resolves.toEqual({ version: '0.13' });
  });

  it('sendRaw is fire-and-forget: it goes out without a requestId and returns true', async () => {
    const bridge = await connectedBridge();

    const ok = bridge.sendRaw({ type: MessageType.PANEL_FOCUSED, payload: { panelId: 'main' }, timestamp: 5 });

    expect(ok).toBe(true);
    expect(sent()).toEqual([{ type: MessageType.PANEL_FOCUSED, payload: { panelId: 'main' }, timestamp: 5 }]);
  });
});

describe('getBridge() connects over Tauri IPC', () => {
  beforeEach(() => {
    resetBridge();
    _resetRuntimeCache();
  });
  afterEach(() => {
    resetBridge();
    delete (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
    _resetRuntimeCache();
    vi.unstubAllGlobals();
  });

  it('it connects over IPC and opens no WebSocket', async () => {
    (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__ = {};
    const webSocket = vi.fn();
    vi.stubGlobal('WebSocket', webSocket);

    const bridge = getBridge();
    await vi.waitFor(() => expect(bridge.isConnected).toBe(true));

    expect(tauri.listenedEvents).toEqual([TAURI_PUSH_EVENT]);
    expect(webSocket).not.toHaveBeenCalled();
  });
});
