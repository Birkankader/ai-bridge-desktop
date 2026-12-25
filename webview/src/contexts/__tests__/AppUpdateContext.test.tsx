import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, render, waitFor } from '@testing-library/react';
import { MessageType } from '@/shared';

/**
 * What every window knows about updating AI Bridge: the update a check found, the user's "not now"
 * for that version, and how an install is going. The host's pushes are replayed by hand.
 */

type Handler = (message: { payload?: unknown }) => void;
const handlers = new Map<string, Set<Handler>>();
const send = vi.fn();
vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({
    isConnected: true,
    send,
    subscribe: (type: string, handler: Handler) => {
      if (!handlers.has(type)) handlers.set(type, new Set());
      handlers.get(type)!.add(handler);
      return () => handlers.get(type)!.delete(handler);
    },
  }),
}));

import { AppUpdateProvider, useAppUpdate, DISMISSED_VERSION_KEY, type AppUpdateValue } from '../AppUpdateContext';

let current: AppUpdateValue;
function Probe() {
  current = useAppUpdate();
  return null;
}

/** What the window sent of one type (the ask for what is known, CHECK_FOR_UPDATE { cached }, is its own thing). */
const sent = (type: MessageType) => send.mock.calls.filter(([sentType]) => sentType === type);

const push = (type: MessageType, payload: unknown) =>
  act(() => { handlers.get(type)?.forEach((handler) => handler({ payload })); });

const UPDATE = { version: '0.14.0', currentVersion: '0.13.0', notes: 'Faster start.' };

function mount() {
  return render(<AppUpdateProvider><Probe /></AppUpdateProvider>);
}

beforeEach(() => {
  handlers.clear();
  send.mockReset();
  sessionStorage.clear();
});
afterEach(cleanup);

describe('how the last check ended', () => {
  it('is unknown until one was made since the app started', async () => {
    send.mockResolvedValue({ status: 'ok', available: false, currentVersion: '0.13.0' });
    mount();
    await waitFor(() => expect(sent(MessageType.CHECK_FOR_UPDATE)).toHaveLength(1));
    expect(current.lastCheck).toBeNull();
  });

  it('follows a check this window did not ask for: the start-up one, or another window\'s', () => {
    mount();
    push(MessageType.UPDATE_CHECKED, { checkedAt: 1000 });
    expect(current.lastCheck).toEqual({ at: 1000 });
    push(MessageType.UPDATE_CHECKED, { checkedAt: 2000, checkError: 'the feed answered 404' });
    expect(current.lastCheck).toEqual({ at: 2000, error: 'the feed answered 404' });
    push(MessageType.UPDATE_CHECKED, {});
    expect(current.lastCheck).toEqual({ at: 2000, error: 'the feed answered 404' });
  });

  it('is told to a window that opens after the check', async () => {
    send.mockResolvedValue({ status: 'ok', available: false, currentVersion: '0.13.0', checkedAt: 1000, checkError: 'no network' });
    mount();
    await waitFor(() => expect(current.lastCheck).toEqual({ at: 1000, error: 'no network' }));
    expect(current.available).toBeNull();
  });

  it('is known at once after this window\'s own check, a failed one too', async () => {
    mount();
    send.mockResolvedValueOnce({ status: 'ok', available: false, currentVersion: '0.13.0' });
    await act(async () => { await current.checkNow(); });
    expect(current.lastCheck?.at).toBeGreaterThan(0);
    expect(current.lastCheck?.error).toBeUndefined();

    send.mockResolvedValueOnce({ status: 'error', error: 'no network' });
    await act(async () => { await current.checkNow(); });
    expect(current.lastCheck?.error).toBe('no network');
  });
});

describe('the update a check found', () => {
  it('goes away when the channel that offered it is left', () => {
    mount();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    expect(current.available?.version).toBe('0.14.0');
    push(MessageType.UPDATE_WITHDRAWN, {});
    expect(current.available).toBeNull();
    expect(current.bannerVisible).toBe(false);
  });

  it('shows nothing until the host announces one', () => {
    mount();
    expect(current.available).toBeNull();
    expect(current.bannerVisible).toBe(false);
    expect(current.install.phase).toBe('idle');
    expect(sent(MessageType.INSTALL_UPDATE)).toHaveLength(0);
  });

  it('is announced by UPDATE_AVAILABLE and downloads nothing by itself', () => {
    mount();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    expect(current.available).toEqual(UPDATE);
    expect(current.bannerVisible).toBe(true);
    expect(sent(MessageType.INSTALL_UPDATE)).toHaveLength(0);
  });

  it('asks the host what is known when it connects, and does not ask the feed', async () => {
    send.mockResolvedValue({ status: 'ok', available: false, currentVersion: '0.13.0' });
    mount();
    await waitFor(() => expect(sent(MessageType.CHECK_FOR_UPDATE)).toHaveLength(1));
    expect(sent(MessageType.CHECK_FOR_UPDATE)[0]).toEqual([MessageType.CHECK_FOR_UPDATE, { cached: true }]);
    expect(current.available).toBeNull();
  });

  it('shows an update the host already knows of, as a window that opened late needs', async () => {
    send.mockResolvedValue({ status: 'ok', available: true, ...UPDATE });
    mount();
    await waitFor(() => expect(current.available).toEqual(UPDATE));
    expect(current.bannerVisible).toBe(true);
  });

  it('takes a "not configured" or failed ask as nothing to offer', async () => {
    send.mockResolvedValueOnce({ status: 'disabled', reason: 'not-configured' });
    mount();
    await waitFor(() => expect(sent(MessageType.CHECK_FOR_UPDATE)).toHaveLength(1));
    expect(current.available).toBeNull();
    cleanup();

    send.mockRejectedValueOnce(new Error('Request timed out'));
    mount();
    await waitFor(() => expect(sent(MessageType.CHECK_FOR_UPDATE)).toHaveLength(2));
    expect(current.available).toBeNull();
  });

  it('ignores an announcement without a version', () => {
    mount();
    push(MessageType.UPDATE_AVAILABLE, {});
    expect(current.available).toBeNull();
  });
});

describe('dismissing', () => {
  it('hides the banner for that version', () => {
    mount();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    act(() => current.dismiss());
    expect(current.bannerVisible).toBe(false);
    expect(current.available).toEqual(UPDATE);
    expect(sent(MessageType.INSTALL_UPDATE)).toHaveLength(0);
    // A repeat of the same announcement (another check) does not bring it back.
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    expect(current.bannerVisible).toBe(false);
  });

  it('does not hide a newer version', () => {
    mount();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    act(() => current.dismiss());
    push(MessageType.UPDATE_AVAILABLE, { ...UPDATE, version: '0.15.0' });
    expect(current.bannerVisible).toBe(true);
  });

  it('lasts as long as the window does, and ends with the next start', () => {
    const first = mount();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    act(() => current.dismiss());
    expect(sessionStorage.getItem(DISMISSED_VERSION_KEY)).toBe('0.14.0');
    first.unmount();

    // A reload of the same window: still dismissed.
    mount();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    expect(current.bannerVisible).toBe(false);
    cleanup();

    // The next start has an empty session storage.
    sessionStorage.clear();
    mount();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    expect(current.bannerVisible).toBe(true);
  });

  it('works when the storage is blocked', () => {
    const blocked = vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => { throw new Error('blocked'); });
    mount();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    act(() => current.dismiss());
    expect(current.bannerVisible).toBe(false);
    blocked.mockRestore();
  });
});

describe('installing', () => {
  it('sends INSTALL_UPDATE only when asked, and then follows the progress pushes', async () => {
    send.mockResolvedValue({ status: 'ok' });
    mount();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    expect(sent(MessageType.INSTALL_UPDATE)).toHaveLength(0);

    await act(async () => { await current.installAndRestart(); });
    expect(sent(MessageType.INSTALL_UPDATE)).toHaveLength(1);
    expect(current.install).toEqual({ phase: 'starting' });

    push(MessageType.UPDATE_PROGRESS, { downloaded: 50, total: 200 });
    expect(current.install).toEqual({ phase: 'downloading', downloaded: 50, total: 200 });
    push(MessageType.UPDATE_PROGRESS, { downloaded: 200, total: 200 });
    push(MessageType.UPDATE_PROGRESS, { phase: 'installing' });
    expect(current.install).toEqual({ phase: 'installing' });
  });

  it('says a reply is running when the host answers busy, and can be tried again', async () => {
    mount();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    send.mockResolvedValueOnce({ status: 'busy', reason: 'reply' });
    await act(async () => { await current.installAndRestart(); });
    expect(current.install).toEqual({ phase: 'busy', busyReason: 'reply' });

    send.mockResolvedValueOnce({ status: 'ok' });
    await act(async () => { await current.installAndRestart(); });
    expect(current.install.phase).toBe('starting');
  });

  it('keeps the reason of every busy answer, and the count of background tasks', async () => {
    mount();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    for (const reason of ['reply', 'cliUpdate', 'harnessInstall', 'mcpSignIn', 'rewind', 'mcpConfig'] as const) {
      send.mockResolvedValueOnce({ status: 'busy', reason });
      await act(async () => { await current.installAndRestart(); });
      expect(current.install).toEqual({ phase: 'busy', busyReason: reason });
    }
    send.mockResolvedValueOnce({ status: 'busy', reason: 'backgroundTasks', count: 3 });
    await act(async () => { await current.installAndRestart(); });
    expect(current.install).toEqual({ phase: 'busy', busyReason: 'backgroundTasks', backgroundTasks: 3 });
  });

  it('treats a busy answer without a reason as a running reply', async () => {
    mount();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    send.mockResolvedValueOnce({ status: 'busy' });
    await act(async () => { await current.installAndRestart(); });
    expect(current.install).toEqual({ phase: 'busy', busyReason: 'reply' });
  });

  it('sends allowBackgroundTasks only for "Install anyway", and a plain install sends no payload', async () => {
    mount();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    send.mockResolvedValue({ status: 'ok' });

    await act(async () => { await current.installAndRestart(); });
    expect(send).toHaveBeenLastCalledWith(MessageType.INSTALL_UPDATE);
    await act(async () => { await current.installAndRestart({}); });
    expect(send).toHaveBeenLastCalledWith(MessageType.INSTALL_UPDATE);
    await act(async () => { await current.installAndRestart({ allowBackgroundTasks: false }); });
    expect(send).toHaveBeenLastCalledWith(MessageType.INSTALL_UPDATE);

    await act(async () => { await current.installAndRestart({ allowBackgroundTasks: true }); });
    expect(send).toHaveBeenLastCalledWith(MessageType.INSTALL_UPDATE, { allowBackgroundTasks: true });
  });

  it('reports an error answer, and a request that failed', async () => {
    mount();
    send.mockResolvedValueOnce({ status: 'error', error: 'There is no update to install.' });
    await act(async () => { await current.installAndRestart(); });
    expect(current.install).toEqual({ phase: 'failed', error: 'There is no update to install.' });

    send.mockRejectedValueOnce(new Error('Request timed out'));
    await act(async () => { await current.installAndRestart(); });
    expect(current.install).toEqual({ phase: 'failed', error: 'Request timed out' });
  });

  it('follows a stop the host pushes after it said yes: busy, or failed with the reason', async () => {
    send.mockResolvedValue({ status: 'ok' });
    mount();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    await act(async () => { await current.installAndRestart(); });

    push(MessageType.UPDATE_PROGRESS, { phase: 'busy', reason: 'reply' });
    expect(current.install).toEqual({ phase: 'busy', busyReason: 'reply' });
    push(MessageType.UPDATE_PROGRESS, { phase: 'busy', reason: 'backgroundTasks', count: 2 });
    expect(current.install).toEqual({ phase: 'busy', busyReason: 'backgroundTasks', backgroundTasks: 2 });
    push(MessageType.UPDATE_PROGRESS, { phase: 'failed', error: 'signature does not match' });
    expect(current.install).toEqual({ phase: 'failed', error: 'signature does not match' });
  });

  it('is followed by a window that did not start it', () => {
    mount();
    push(MessageType.UPDATE_PROGRESS, { downloaded: 1, total: 10 });
    expect(current.install.phase).toBe('downloading');
  });

  it('puts the offer back when an automatic install gave way, with nothing to say about it', () => {
    mount();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    push(MessageType.UPDATE_PROGRESS, { downloaded: 10, total: 200 });
    expect(current.install.phase).toBe('downloading');

    push(MessageType.UPDATE_PROGRESS, { phase: 'postponed' });
    expect(current.install).toEqual({ phase: 'idle' });
    expect(current.available?.version).toBe('0.14.0');
    expect(current.bannerVisible).toBe(true);
  });
});

describe('checking now', () => {
  it('reports an update, and announces it to this window too', async () => {
    send.mockResolvedValue({ status: 'ok', available: true, ...UPDATE });
    mount();
    let outcome: unknown;
    await act(async () => { outcome = await current.checkNow(); });
    expect(sent(MessageType.CHECK_FOR_UPDATE).some(([, payload]) => payload === undefined)).toBe(true);
    expect(outcome).toEqual({ kind: 'available', update: UPDATE });
    expect(current.available).toEqual(UPDATE);
  });

  it('reports being up to date, and forgets an update that is gone', async () => {
    mount();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    send.mockResolvedValue({ status: 'ok', available: false, currentVersion: '0.13.0' });
    let outcome: unknown;
    await act(async () => { outcome = await current.checkNow(); });
    expect(outcome).toEqual({ kind: 'up-to-date', currentVersion: '0.13.0' });
    expect(current.available).toBeNull();
  });

  it('reports a build without an update feed', async () => {
    send.mockResolvedValue({ status: 'disabled', reason: 'not-configured' });
    mount();
    let outcome: unknown;
    await act(async () => { outcome = await current.checkNow(); });
    expect(outcome).toEqual({ kind: 'not-configured' });
  });

  it('reports an error answer and a failed request, and never rejects', async () => {
    mount();
    send.mockResolvedValueOnce({ status: 'error', error: 'could not reach the update server' });
    let outcome: unknown;
    await act(async () => { outcome = await current.checkNow(); });
    expect(outcome).toEqual({ kind: 'error', error: 'could not reach the update server' });

    send.mockRejectedValueOnce(new Error('Request timed out'));
    await act(async () => { outcome = await current.checkNow(); });
    expect(outcome).toEqual({ kind: 'error', error: 'Request timed out' });
  });
});

describe('the provider', () => {
  it('stops listening when it goes away', async () => {
    const view = mount();
    await waitFor(() => expect(handlers.get(MessageType.UPDATE_AVAILABLE)?.size).toBe(1));
    view.unmount();
    expect(handlers.get(MessageType.UPDATE_AVAILABLE)?.size).toBe(0);
    expect(handlers.get(MessageType.UPDATE_PROGRESS)?.size).toBe(0);
  });
});
