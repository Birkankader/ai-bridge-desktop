import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, render, waitFor } from '@testing-library/react';
import { MessageType } from '@/shared';
import { resetWhatsNewForTests, whatsNewFor, WHATS_NEW_KEY } from '@/components/WhatsNew/whatsNewStore';

/**
 * What the update state hands to "what's new": the version that is running, and the notes of an
 * update at the moment its installer takes over.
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

import { AppUpdateProvider, useAppUpdate, type AppUpdateValue } from '../AppUpdateContext';

let current: AppUpdateValue;
function Probe() {
  current = useAppUpdate();
  return null;
}

const push = (type: MessageType, payload: unknown) =>
  act(() => { handlers.get(type)?.forEach((handler) => handler({ payload })); });

const UPDATE = { version: '0.14.0', currentVersion: '0.13.0', notes: '- Faster start.', date: '2026-11-02T10:00:00Z' };

function mount() {
  return render(<AppUpdateProvider><Probe /></AppUpdateProvider>);
}

beforeEach(() => {
  handlers.clear();
  send.mockReset();
  localStorage.clear();
  sessionStorage.clear();
  resetWhatsNewForTests();
});
afterEach(cleanup);

describe('the version that is running', () => {
  it('is unknown until the host says, and known from the ask every window makes when it connects', async () => {
    send.mockResolvedValue({ status: 'ok', available: false, currentVersion: '0.13.0' });
    mount();
    expect(current.currentVersion).toBeNull();
    await waitFor(() => expect(current.currentVersion).toBe('0.13.0'));
  });

  it('comes with an update the host already knows of, and with one it announces', async () => {
    send.mockResolvedValue({ status: 'ok', available: true, ...UPDATE });
    mount();
    await waitFor(() => expect(current.currentVersion).toBe('0.13.0'));
    cleanup();

    send.mockResolvedValue({ status: 'disabled', reason: 'not-configured' });
    mount();
    await waitFor(() => expect(send).toHaveBeenCalledTimes(2));
    expect(current.currentVersion).toBeNull();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    expect(current.currentVersion).toBe('0.13.0');
  });

  it('stays unknown in a build without an update feed', async () => {
    send.mockResolvedValue({ status: 'disabled', reason: 'not-configured' });
    mount();
    await waitFor(() => expect(send).toHaveBeenCalledTimes(1));
    expect(current.currentVersion).toBeNull();
  });
});

describe('the notes of an update', () => {
  it('are kept for the new version when the installer takes over, and not before', () => {
    send.mockResolvedValue({ status: 'disabled', reason: 'not-configured' });
    mount();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    push(MessageType.UPDATE_PROGRESS, { downloaded: 10, total: 100 });
    expect(localStorage.getItem(WHATS_NEW_KEY)).toBeNull();

    push(MessageType.UPDATE_PROGRESS, { phase: 'installing' });
    expect(whatsNewFor('0.14.0')).toEqual({ version: '0.14.0', notes: '- Faster start.', date: '2026-11-02T10:00:00Z', seen: false });
    // They are the new version's to show: the one that is still running has nothing.
    expect(whatsNewFor('0.13.0')).toBeNull();
  });

  it('are not kept for an install that never reached the installer', () => {
    send.mockResolvedValue({ status: 'disabled', reason: 'not-configured' });
    mount();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    push(MessageType.UPDATE_PROGRESS, { phase: 'failed', error: 'no network' });
    push(MessageType.UPDATE_PROGRESS, { phase: 'busy', reason: 'reply' });
    expect(localStorage.getItem(WHATS_NEW_KEY)).toBeNull();
  });

  it('keep nothing when the feed carried none, or when this window never learned of the update', () => {
    send.mockResolvedValue({ status: 'disabled', reason: 'not-configured' });
    mount();
    push(MessageType.UPDATE_PROGRESS, { phase: 'installing' });
    expect(localStorage.getItem(WHATS_NEW_KEY)).toBeNull();

    push(MessageType.UPDATE_AVAILABLE, { version: '0.14.0', currentVersion: '0.13.0' });
    push(MessageType.UPDATE_PROGRESS, { phase: 'installing' });
    expect(localStorage.getItem(WHATS_NEW_KEY)).toBeNull();
  });
});
