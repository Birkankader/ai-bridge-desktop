import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Bridge } from '../Bridge';
import { IDLE_RECONNECT_STATUS, type Connector, type RawMessageHandler } from '../Connector';
import { LogForwarder } from '../../logging/LogForwarder';
import { MessageType } from '@/shared';
vi.mock('../authToken', () => ({ ensureAuthTokenReady: () => new Promise(() => {}), authSubprotocols: () => [], isRemoteBlocked: () => false }));
let receive: RawMessageHandler;
let forwarder: LogForwarder;
let bridge: Bridge;
let sent: IPCMessage[];
beforeEach(() => {
  for (const method of ['log', 'info', 'warn', 'error', 'debug'] as const) vi.spyOn(console, method).mockImplementation(() => {});
  forwarder = new LogForwarder(); forwarder.start(); sent = [];
  const connector: Connector = {
    isConnected: true, connect: async () => {}, ensureReady: async () => {}, disconnect: () => {},
    send: message => { sent.push(message); }, onConnectionChange: () => () => {},
    onMessage: handler => { receive = handler; return () => {}; },
    reconnectStatus: IDLE_RECONNECT_STATUS, onReconnectStatusChange: () => () => {}, retryNow: () => {},
  };
  bridge = new Bridge(connector);
});
afterEach(() => { bridge.disconnect(); forwarder.dispose(); vi.restoreAllMocks(); });
describe('stream logging does not duplicate provider data', () => {
  it('delivers a burst unchanged without copying its payloads into diagnostic history', () => {
    const events: IPCMessage[] = [];
    bridge.subscribe(MessageType.CLI_EVENT, message => events.push(message));
    forwarder.clearHistory();
    const payload = { type: 'stream_event', delta: { text: 'stream-content-'.repeat(5000) } };
    for (let i = 0; i < 100; i++) receive({ type: MessageType.CLI_EVENT, payload, timestamp: i });
    expect(events).toHaveLength(100);
    expect(events.every(event => event.payload === payload)).toBe(true);
    expect(forwarder.getHistoryText().length).toBeLessThan(1000);
  });
  it('retains request diagnostics and acknowledgements without serializing prompt or reply bodies', async () => {
    const content = 'private-large-prompt-'.repeat(5000);
    const response = bridge.request(MessageType.SEND_MESSAGE, { content });
    const request = sent[0]!;
    expect(request.payload?.content).toBe(content);
    const result = { requestId: request.requestId, value: 'large-reply-'.repeat(5000) };
    receive({ type: MessageType.ACK, requestId: request.requestId, payload: result, timestamp: 0 });
    expect(await response).toBe(result);
    expect(forwarder.getHistoryText()).toContain(MessageType.SEND_MESSAGE);
    expect(forwarder.getHistoryText().length).toBeLessThan(1000);
  });
});
