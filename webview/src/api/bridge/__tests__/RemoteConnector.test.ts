import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { REMOTE_CLOSE_REVOKED, REMOTE_CLOSE_TAKEN_OVER, REMOTE_REFUSED_EVENT, RemoteConnector } from '../RemoteConnector';
import { clearRemoteToken, readRemoteToken, remoteClientId, saveRemoteToken } from '../remoteSession';
import { MessageType } from '@/shared';
import { renderHook } from '@testing-library/react';
import { setRemoteContentHidden, useRemoteContentHidden } from '../remoteContent';

class FakeSocket {
  sent: string[] = [];
  closedByPage = false;
  onopen: (() => void) | null = null;
  onmessage: ((event: { data: unknown }) => void) | null = null;
  onclose: ((event: { code: number }) => void) | null = null;
  constructor(
    readonly url: string,
    readonly protocols: string[],
  ) {}
  send(text: string) {
    this.sent.push(text);
  }
  close() {
    this.closedByPage = true;
  }
}

function setup(check: 'ok' | 'refused' | 'unreachable' = 'unreachable') {
  const sockets: FakeSocket[] = [];
  const reload = vi.fn();
  const checker = vi.fn(async () => check);
  const connector = new RemoteConnector({
    createSocket: (url, protocols) => {
      const socket = new FakeSocket(url, protocols);
      sockets.push(socket);
      return socket as unknown as WebSocket;
    },
    check: checker,
    reload,
  });
  return { connector, sockets, reload, checker };
}

beforeEach(() => {
  vi.useFakeTimers();
  window.localStorage.clear();
  window.sessionStorage.clear();
  saveRemoteToken('the-key');
});

afterEach(() => {
  vi.useRealTimers();
  clearRemoteToken();
});

describe('RemoteConnector', () => {
  it('sends the key beside the marker and never in the address', async () => {
    const { connector, sockets } = setup();
    const opened = connector.connect();
    expect(sockets[0].protocols).toEqual(['ai-bridge-auth', 'the-key']);
    expect(sockets[0].url).toContain(`/remote/ws?client=${remoteClientId()}`);
    expect(sockets[0].url).not.toContain('the-key');
    sockets[0].onopen?.();
    await opened;
    expect(connector.isConnected).toBe(true);
    expect(JSON.parse(sockets[0].sent[0]).type).toBe(MessageType.CLIENT_INFO);
  });

  it('hands every envelope to the handlers, and says when the computer refused something', async () => {
    const { connector, sockets } = setup();
    const opened = connector.connect();
    sockets[0].onopen?.();
    await opened;
    const handler = vi.fn();
    connector.onMessage(handler);
    const refused = vi.fn();
    window.addEventListener(REMOTE_REFUSED_EVENT, refused);
    sockets[0].onmessage?.({ data: JSON.stringify({ type: 'ACK', requestId: 'a', payload: {} }) });
    expect(refused).not.toHaveBeenCalled();
    sockets[0].onmessage?.({
      data: JSON.stringify({ type: 'ERROR', requestId: 'b', payload: { error: 'no', refused: 'dialog' } }),
    });
    sockets[0].onmessage?.({ data: 'not json' });
    window.removeEventListener(REMOTE_REFUSED_EVENT, refused);
    expect(handler).toHaveBeenCalledTimes(2);
    expect((refused.mock.calls[0][0] as CustomEvent).detail).toEqual({ code: 'dialog' });
  });

  it('a removed device forgets its key and goes back to the code', async () => {
    const { connector, sockets, reload } = setup();
    const opened = connector.connect();
    sockets[0].onopen?.();
    await opened;
    sockets[0].onclose?.({ code: REMOTE_CLOSE_REVOKED });
    expect(connector.isConnected).toBe(false);
    expect(readRemoteToken()).toBeNull();
    expect(reload).toHaveBeenCalledTimes(1);
  });

  it('a tab that was taken over gets a connection of its own and keeps its key', async () => {
    const { connector, sockets, reload } = setup();
    const opened = connector.connect();
    sockets[0].onopen?.();
    await opened;
    const name = remoteClientId();
    sockets[0].onclose?.({ code: REMOTE_CLOSE_TAKEN_OVER });
    expect(remoteClientId()).not.toBe(name);
    expect(readRemoteToken()).toBe('the-key');
    expect(reload).toHaveBeenCalledTimes(1);
  });

  it('after a drop it waits for the computer, backing off, then loads again', async () => {
    const { connector, sockets, reload, checker } = setup('unreachable');
    const opened = connector.connect();
    sockets[0].onopen?.();
    await opened;
    const changes: boolean[] = [];
    connector.onConnectionChange((connected) => changes.push(connected));
    sockets[0].onclose?.({ code: 1006 });
    expect(changes).toEqual([false]);
    expect(() => connector.send({ type: 'X', payload: {}, timestamp: 0 })).toThrow();
    await expect(connector.ensureReady()).rejects.toThrow();

    await vi.advanceTimersByTimeAsync(1_000);
    expect(checker).toHaveBeenCalledTimes(1);
    expect(reload).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1_999);
    expect(checker).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(1);
    expect(checker).toHaveBeenCalledTimes(2);

    checker.mockResolvedValue('ok');
    await vi.advanceTimersByTimeAsync(4_000);
    expect(reload).toHaveBeenCalledTimes(1);
    expect(sockets).toHaveLength(1);
    expect(readRemoteToken()).toBe('the-key');
  });

  it('a key the computer no longer knows is forgotten when the socket could not say so', async () => {
    const { connector, sockets, reload } = setup('refused');
    void connector.connect().catch(() => {});
    sockets[0].onclose?.({ code: 1006 });
    await vi.advanceTimersByTimeAsync(1_000);
    expect(readRemoteToken()).toBeNull();
    expect(reload).toHaveBeenCalledTimes(1);
    connector.disconnect();
  });

  it('a good key with a socket that never opened tries again under a new name', async () => {
    const { connector, sockets, reload } = setup('ok');
    const opened = connector.connect();
    const name = remoteClientId();
    sockets[0].onclose?.({ code: 1006 });
    await vi.advanceTimersByTimeAsync(1_000);
    expect(reload).not.toHaveBeenCalled();
    expect(sockets).toHaveLength(2);
    expect(remoteClientId()).not.toBe(name);
    sockets[1].onopen?.();
    await opened;
    expect(connector.isConnected).toBe(true);
  });

  it('a phone that wakes does not wait out the backoff', async () => {
    const { connector, sockets, checker } = setup('unreachable');
    const opened = connector.connect();
    sockets[0].onopen?.();
    await opened;
    sockets[0].onclose?.({ code: 1006 });
    window.dispatchEvent(new Event('online'));
    await vi.advanceTimersByTimeAsync(0);
    expect(checker).toHaveBeenCalledTimes(1);
    connector.disconnect();
  });

  it('disconnect closes the socket and stops retrying', async () => {
    const { connector, sockets, checker, reload } = setup('ok');
    const opened = connector.connect();
    sockets[0].onopen?.();
    await opened;
    const socket = sockets[0];
    connector.disconnect();
    expect(socket.closedByPage).toBe(true);
    socket.onclose?.({ code: 1000 });
    await vi.advanceTimersByTimeAsync(60_000);
    expect(checker).not.toHaveBeenCalled();
    expect(reload).not.toHaveBeenCalled();
  });

  it('with no key there is no socket', () => {
    clearRemoteToken();
    const { connector, sockets, reload } = setup();
    void connector.connect().catch(() => {});
    expect(sockets).toHaveLength(0);
    expect(reload).toHaveBeenCalledTimes(1);
    connector.disconnect();
  });
});

describe('contents hidden from this device', () => {
  afterEach(() => setRemoteContentHidden(false));

  it('is what the computer says first, and no handler sees the message', () => {
    const { connector, sockets } = setup();
    const heard = vi.fn();
    connector.onMessage(heard);
    void connector.connect();
    sockets[0].onopen?.();
    expect(renderHook(() => useRemoteContentHidden()).result.current).toBe(false);
    sockets[0].onmessage?.({ data: JSON.stringify({ type: MessageType.REMOTE_CONTENT_HIDDEN, payload: {} }) });
    expect(renderHook(() => useRemoteContentHidden()).result.current).toBe(true);
    expect(heard).not.toHaveBeenCalled();
  });
});
