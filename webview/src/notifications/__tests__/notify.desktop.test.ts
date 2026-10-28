import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';
import { NotificationKind, SOUND_OFF } from '../types';
import { _resetRuntimeCache } from '@/config/environment';

const playMock = vi.fn();
vi.mock('@/api/ClaudeCodeApi', () => ({
  api: { sounds: { play: (...args: unknown[]) => playMock(...args) } },
}));

const sendRaw = vi.fn();
vi.mock('@/api/bridge/Bridge', () => ({
  getBridge: () => ({ sendRaw }),
}));

import { notify } from '../notify';

const markers = () => window as unknown as { __TAURI_INTERNALS__?: unknown };
const constructed = vi.fn();

class SpyNotification {
  static permission: NotificationPermission = 'granted';
  static requestPermission = vi.fn();
  constructor(...args: unknown[]) {
    constructed(...args);
  }
}

beforeEach(() => {
  sendRaw.mockReset().mockReturnValue(true);
  playMock.mockReset().mockResolvedValue(undefined);
  constructed.mockReset();
  (globalThis as unknown as { Notification: unknown }).Notification = SpyNotification;
  markers().__TAURI_INTERNALS__ = {};
  _resetRuntimeCache();
  window.history.pushState({}, '', '/');
});

afterEach(() => {
  delete markers().__TAURI_INTERNALS__;
  delete (globalThis as unknown as { Notification?: unknown }).Notification;
  _resetRuntimeCache();
  vi.restoreAllMocks();
});

describe('notify() in the desktop app', () => {
  it('asks the host for an OS notification instead of constructing a Notification', () => {
    window.history.pushState({}, '', '/sessions/sess-77?workingDir=%2Fp');

    notify(NotificationKind.SESSION_COMPLETE, { sessionTitle: 'Refactor auth' }, SOUND_OFF);

    expect(constructed).not.toHaveBeenCalled();
    expect(sendRaw).toHaveBeenCalledTimes(1);
    expect(sendRaw).toHaveBeenCalledWith({
      type: MessageType.SHOW_NOTIFICATION,
      payload: { title: 'Refactor auth', body: 'Response complete', sessionId: 'sess-77' },
      timestamp: expect.any(Number),
    });
  });

  it('needs no permission: it sends even when the browser permission was never granted', () => {
    SpyNotification.permission = 'default';

    notify(NotificationKind.AWAITING_PERMISSION, { sessionTitle: 't' }, SOUND_OFF);

    expect(sendRaw).toHaveBeenCalledTimes(1);
    SpyNotification.permission = 'granted';
  });

  it('works where the Notification API does not exist at all', () => {
    delete (globalThis as unknown as { Notification?: unknown }).Notification;

    notify(NotificationKind.STREAM_ERROR, { sessionTitle: null }, SOUND_OFF);

    expect(sendRaw).toHaveBeenCalledWith(
      expect.objectContaining({ type: MessageType.SHOW_NOTIFICATION, payload: expect.objectContaining({ title: 'AI Bridge' }) }),
    );
  });

  it('leaves sessionId out when the window is not showing a session', () => {
    window.history.pushState({}, '', '/sessions/new');

    notify(NotificationKind.SESSION_COMPLETE, { sessionTitle: 't' }, SOUND_OFF);

    const payload = sendRaw.mock.calls[0][0].payload as Record<string, unknown>;
    expect(payload).toEqual({ title: 't', body: 'Response complete' });
    expect('sessionId' in payload).toBe(false);
  });

  it('prefers the session the caller names over the route', () => {
    window.history.pushState({}, '', '/sessions/from-route');

    notify(NotificationKind.SESSION_COMPLETE, { sessionTitle: 't', sessionId: 'from-caller' }, SOUND_OFF);

    expect((sendRaw.mock.calls[0][0].payload as Record<string, unknown>).sessionId).toBe('from-caller');
  });

  it('still plays the chosen sound through the host, and stays silent when it is off', () => {
    notify(NotificationKind.SESSION_COMPLETE, { sessionTitle: 't' }, 'Glass');
    expect(playMock).toHaveBeenCalledWith('Glass');

    playMock.mockClear();
    notify(NotificationKind.SESSION_COMPLETE, { sessionTitle: 't' }, SOUND_OFF);
    expect(playMock).not.toHaveBeenCalled();
  });

  it('does not propagate failures from the sound request to the caller', async () => {
    playMock.mockRejectedValueOnce(new Error('spawn failed'));
    const warnSpy = vi.spyOn(console, 'warn').mockImplementation(() => {});

    expect(() => notify(NotificationKind.SESSION_COMPLETE, { sessionTitle: 't' }, 'Glass')).not.toThrow();

    // Allow the microtask attached to the play() promise to run.
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(warnSpy).toHaveBeenCalled();
  });

  it('does not throw when the host is not connected yet', () => {
    sendRaw.mockReturnValue(false);

    expect(() => notify(NotificationKind.SESSION_COMPLETE, { sessionTitle: 't' }, SOUND_OFF)).not.toThrow();
  });
});
