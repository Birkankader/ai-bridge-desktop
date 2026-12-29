import { afterEach, beforeEach, expect, it, vi } from 'vitest';

const connect = vi.hoisted(() => vi.fn(async () => {}));
vi.mock('../RemoteConnector', () => ({
  RemoteConnector: class {
    isConnected = false;
    connect = connect;
    disconnect() {}
    async ensureReady() {}
    send() {}
    onConnectionChange() { return () => {}; }
    onMessage() { return () => {}; }
  },
}));

const marker = document.createElement('meta');
marker.name = 'ai-bridge-remote';

beforeEach(() => {
  vi.resetModules();
  connect.mockClear();
  window.localStorage.clear();
  document.head.append(marker);
});
afterEach(() => {
  marker.remove();
  window.localStorage.clear();
});

// Modules ask for the bridge while they load. Connecting without a key loaded the page again before the
// box for the code was drawn, so no new device could be paired.
it('a device without a key does not connect, and one with a key does', async () => {
  (await import('../Bridge')).getBridge();
  expect(connect).not.toHaveBeenCalled();

  vi.resetModules();
  (await import('../remoteSession')).saveRemoteToken('the-key');
  (await import('../Bridge')).getBridge();
  expect(connect).toHaveBeenCalledTimes(1);
});
