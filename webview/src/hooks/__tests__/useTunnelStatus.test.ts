import { act, renderHook, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';
import { i18n } from '@/i18n';
import { useTunnelStatus } from '../useTunnelStatus';

const mocks = vi.hoisted(() => ({
  send: vi.fn(),
  subscribe: vi.fn(),
  connected: true,
  handlers: {} as Record<string, (message: unknown) => void>,
}));

vi.mock('../useBridge', () => ({
  useBridge: () => ({ send: mocks.send, subscribe: mocks.subscribe, isConnected: mocks.connected }),
}));

type Reply = () => Promise<unknown>;
let replies: Record<string, Reply> = {};

const okStatus = { status: 'ok', tunnel: { enabled: false, url: null }, sleepGuard: { enabled: false } };
const defaultReplies = (): Record<string, Reply> => ({
  [MessageType.GET_TUNNEL_STATUS]: async () => okStatus,
  [MessageType.GET_TUNNEL_PREREQS]: async () => ({ status: 'ok', cloudflaredAvailable: true }),
});

const sentOf = (type: string) => mocks.send.mock.calls.filter(([sent]) => sent === type);
const broadcast = (type: string, payload: Record<string, unknown>) =>
  act(() => { mocks.handlers[type]({ type, payload, timestamp: 0 }); });

beforeEach(() => {
  vi.clearAllMocks();
  vi.spyOn(console, 'warn').mockImplementation(() => {});
  mocks.connected = true;
  mocks.handlers = {};
  replies = defaultReplies();
  mocks.subscribe.mockImplementation((type: string, handler: (message: unknown) => void) => {
    mocks.handlers[type] = handler;
    return () => {};
  });
  mocks.send.mockImplementation(async (type: string) => (replies[type] ? replies[type]() : { status: 'ok' }));
});

afterEach(() => vi.restoreAllMocks());

describe('useTunnelStatus', () => {
  it('waits for the connection before reading the status, then reads status and prerequisites once each', async () => {
    mocks.connected = false;
    const { result, rerender } = renderHook(() => useTunnelStatus());
    await act(async () => { await Promise.resolve(); });
    expect(mocks.send).not.toHaveBeenCalled();
    expect(result.current.error).toBeNull();

    replies[MessageType.GET_TUNNEL_STATUS] = async () => ({
      payload: { status: 'ok', tunnel: { enabled: true, url: 'https://t.example' }, sleepGuard: { enabled: true } },
    });
    replies[MessageType.GET_TUNNEL_PREREQS] = async () => ({ status: 'ok', cloudflaredAvailable: false });
    mocks.connected = true;
    rerender();

    await waitFor(() => expect(result.current.cloudflaredAvailable).toBe(false));
    expect(sentOf(MessageType.GET_TUNNEL_STATUS)).toHaveLength(1);
    expect(sentOf(MessageType.GET_TUNNEL_PREREQS)).toHaveLength(1);
    expect(result.current.tunnelEnabled).toBe(true);
    expect(result.current.tunnelUrl).toBe('https://t.example');
    expect(result.current.preventSleep).toBe(true);
    expect(result.current.error).toBeNull();
  });

  it('shows a status-failed error when the status request is rejected, and retry re-reads the status', async () => {
    replies[MessageType.GET_TUNNEL_STATUS] = async () => { throw new Error('No bridge available'); };
    const { result } = renderHook(() => useTunnelStatus());
    await waitFor(() => expect(result.current.errorCode).toBe('status-failed'));
    expect(result.current.error).toBe('No bridge available');

    replies[MessageType.GET_TUNNEL_STATUS] = async () => okStatus;
    await act(async () => { await result.current.retryTunnel(); });

    expect(sentOf(MessageType.GET_TUNNEL_STATUS)).toHaveLength(2);
    expect(sentOf(MessageType.TUNNEL_START)).toHaveLength(0);
    await waitFor(() => expect(result.current.error).toBeNull());
    expect(result.current.errorCode).toBeNull();
  });

  it('treats an error ACK of the status request as a failure too', async () => {
    replies[MessageType.GET_TUNNEL_PREREQS] = async () => ({ status: 'error', error: 'probe failed' });
    const { result } = renderHook(() => useTunnelStatus());
    await waitFor(() => expect(result.current.errorCode).toBe('status-failed'));
    expect(result.current.error).toBe('probe failed');
    expect(result.current.cloudflaredAvailable).toBeNull();
  });

  it('shows stop-failed when TUNNEL_STOP answers with an error, and retry stops again', async () => {
    replies[MessageType.TUNNEL_STOP] = async () => ({ status: 'error', error: 'boom' });
    const { result } = renderHook(() => useTunnelStatus());
    await waitFor(() => expect(sentOf(MessageType.GET_TUNNEL_PREREQS)).toHaveLength(1));

    await act(async () => { await result.current.handleTunnelToggle(false); });
    expect(result.current.errorCode).toBe('stop-failed');
    expect(result.current.error).toBe('boom');
    expect(sentOf(MessageType.TUNNEL_STOP)).toHaveLength(1);

    await act(async () => { await result.current.retryTunnel(); });
    expect(sentOf(MessageType.TUNNEL_STOP)).toHaveLength(2);
    expect(sentOf(MessageType.TUNNEL_START)).toHaveLength(0);
  });

  it('shows stop-failed when TUNNEL_STOP is rejected', async () => {
    replies[MessageType.TUNNEL_STOP] = async () => { throw new Error('timeout'); };
    const { result } = renderHook(() => useTunnelStatus());
    await waitFor(() => expect(sentOf(MessageType.GET_TUNNEL_PREREQS)).toHaveLength(1));

    await act(async () => { await result.current.handleTunnelToggle(false); });
    expect(result.current.errorCode).toBe('stop-failed');
  });

  describe('turning the tunnel off while prevent-sleep is on', () => {
    const tunnelAndSleepGuardOn = async () => {
      replies[MessageType.GET_TUNNEL_STATUS] = async () => ({
        status: 'ok', tunnel: { enabled: true, url: 'https://t.example' }, sleepGuard: { enabled: true },
      });
      const hook = renderHook(() => useTunnelStatus());
      await waitFor(() => expect(hook.result.current.preventSleep).toBe(true));
      return hook;
    };

    it('still stops the tunnel when the sleep guard cannot be released, reports sleep-failed, and retry only releases the guard', async () => {
      replies[MessageType.SLEEP_GUARD_DISABLE] = async () => { throw new Error('guard stuck'); };
      const { result } = await tunnelAndSleepGuardOn();

      await act(async () => { await result.current.handleTunnelToggle(false); });
      expect(sentOf(MessageType.TUNNEL_STOP)).toHaveLength(1);
      expect(result.current.errorCode).toBe('sleep-failed');

      replies[MessageType.SLEEP_GUARD_DISABLE] = async () => ({ status: 'ok' });
      await act(async () => { await result.current.retryTunnel(); });
      expect(sentOf(MessageType.SLEEP_GUARD_DISABLE)).toHaveLength(2);
      expect(sentOf(MessageType.TUNNEL_STOP)).toHaveLength(1);
      expect(result.current.error).toBeNull();
    });

    it('still stops the tunnel when releasing the sleep guard answers with an error ACK', async () => {
      replies[MessageType.SLEEP_GUARD_DISABLE] = async () => ({ status: 'error', error: 'powercfg failed' });
      const { result } = await tunnelAndSleepGuardOn();

      await act(async () => { await result.current.handleTunnelToggle(false); });
      expect(sentOf(MessageType.TUNNEL_STOP)).toHaveLength(1);
      expect(result.current.errorCode).toBe('sleep-failed');
      expect(result.current.error).toBe('powercfg failed');
    });

    it('reports stop-failed when both fail, and retry repeats the stop of the tunnel', async () => {
      replies[MessageType.SLEEP_GUARD_DISABLE] = async () => { throw new Error('guard stuck'); };
      replies[MessageType.TUNNEL_STOP] = async () => ({ status: 'error', error: 'boom' });
      const { result } = await tunnelAndSleepGuardOn();

      await act(async () => { await result.current.handleTunnelToggle(false); });
      expect(sentOf(MessageType.SLEEP_GUARD_DISABLE)).toHaveLength(1);
      expect(sentOf(MessageType.TUNNEL_STOP)).toHaveLength(1);
      expect(result.current.errorCode).toBe('stop-failed');
      expect(result.current.error).toBe('boom');

      replies[MessageType.TUNNEL_STOP] = async () => ({ status: 'ok' });
      await act(async () => { await result.current.retryTunnel(); });
      expect(sentOf(MessageType.TUNNEL_STOP)).toHaveLength(2);
    });
  });

  it('shows sleep-failed when SLEEP_GUARD_ENABLE is rejected, and retry enables it again', async () => {
    replies[MessageType.SLEEP_GUARD_ENABLE] = async () => { throw new Error('denied'); };
    const { result } = renderHook(() => useTunnelStatus());
    await waitFor(() => expect(sentOf(MessageType.GET_TUNNEL_PREREQS)).toHaveLength(1));

    await act(async () => { await result.current.handleSleepToggle(true); });
    expect(result.current.errorCode).toBe('sleep-failed');
    expect(result.current.sleepLoading).toBe(false);

    await act(async () => { await result.current.retryTunnel(); });
    expect(sentOf(MessageType.SLEEP_GUARD_ENABLE)).toHaveLength(2);
    expect(sentOf(MessageType.TUNNEL_START)).toHaveLength(0);
  });

  it('shows sleep-failed when disabling the sleep guard fails, and retry disables it again', async () => {
    replies[MessageType.SLEEP_GUARD_DISABLE] = async () => ({ status: 'error', error: 'nope' });
    const { result } = renderHook(() => useTunnelStatus());
    await waitFor(() => expect(sentOf(MessageType.GET_TUNNEL_PREREQS)).toHaveLength(1));

    await act(async () => { await result.current.handleSleepToggle(false); });
    expect(result.current.errorCode).toBe('sleep-failed');

    await act(async () => { await result.current.retryTunnel(); });
    expect(sentOf(MessageType.SLEEP_GUARD_DISABLE)).toHaveLength(2);
  });

  it('shows pairing-failed when the pairing code is refused, keeps pairUrl empty, and clears on success', async () => {
    replies[MessageType.ISSUE_TUNNEL_PAIRING] = async () => ({ status: 'error', error: 'Tunnel is not running' });
    const { result } = renderHook(() => useTunnelStatus());
    await waitFor(() => expect(sentOf(MessageType.GET_TUNNEL_PREREQS)).toHaveLength(1));

    await act(async () => { await result.current.issuePairing(); });
    expect(result.current.errorCode).toBe('pairing-failed');
    expect(result.current.pairUrl).toBeNull();
    expect(result.current.pairLoading).toBe(false);

    replies[MessageType.ISSUE_TUNNEL_PAIRING] = async () => ({ status: 'ok', pairUrl: 'https://t.example/?pair=abc' });
    await act(async () => { await result.current.issuePairing(); });
    expect(result.current.error).toBeNull();
    expect(result.current.errorCode).toBeNull();
    expect(result.current.pairUrl).toContain('pair=abc');
  });

  it('retry after a pairing failure issues a new pairing code and nothing else', async () => {
    replies[MessageType.ISSUE_TUNNEL_PAIRING] = async () => { throw new Error('No bridge available'); };
    const { result } = renderHook(() => useTunnelStatus());
    await waitFor(() => expect(sentOf(MessageType.GET_TUNNEL_PREREQS)).toHaveLength(1));
    await act(async () => { await result.current.issuePairing(); });
    expect(result.current.errorCode).toBe('pairing-failed');

    replies[MessageType.ISSUE_TUNNEL_PAIRING] = async () => ({ status: 'ok', pairUrl: 'https://t.example/?pair=def' });
    await act(async () => { await result.current.retryTunnel(); });
    expect(sentOf(MessageType.ISSUE_TUNNEL_PAIRING)).toHaveLength(2);
    expect(sentOf(MessageType.TUNNEL_START)).toHaveLength(0);
    expect(result.current.pairUrl).toContain('pair=def');
  });

  it('keeps the pairing callback stable across a failure so a failure cannot re-trigger an effect keyed on it', async () => {
    replies[MessageType.ISSUE_TUNNEL_PAIRING] = async () => ({ status: 'error', error: 'x' });
    const { result } = renderHook(() => useTunnelStatus());
    await waitFor(() => expect(sentOf(MessageType.GET_TUNNEL_PREREQS)).toHaveLength(1));
    const before = result.current.issuePairing;
    await act(async () => { await result.current.issuePairing(); });
    expect(result.current.errorCode).toBe('pairing-failed');
    expect(result.current.issuePairing).toBe(before);
  });

  it('shows the translated generic text, not the transport message, when TUNNEL_START is rejected, and retry starts again', async () => {
    replies[MessageType.TUNNEL_START] = async () => { throw new Error('socket closed'); };
    const { result } = renderHook(() => useTunnelStatus());
    await waitFor(() => expect(sentOf(MessageType.GET_TUNNEL_PREREQS)).toHaveLength(1));

    await act(async () => { await result.current.handleTunnelToggle(true); });
    expect(result.current.errorCode).toBe('unknown');
    expect(result.current.error).toBe(i18n.t('common:tunnelStatusNotice.errors.unknown.detail'));
    expect(result.current.error).not.toContain('socket closed');
    expect(console.warn).toHaveBeenCalledWith('[useTunnelStatus] TUNNEL_START rejected', expect.any(Error));
    expect(result.current.tunnelLoading).toBe(false);

    await act(async () => { await result.current.retryTunnel(); });
    expect(sentOf(MessageType.TUNNEL_START)).toHaveLength(2);
  });

  it('keeps the backend message for an error ACK of TUNNEL_START', async () => {
    replies[MessageType.TUNNEL_START] = async () => ({ status: 'error', error: 'port in use' });
    const { result } = renderHook(() => useTunnelStatus());
    await waitFor(() => expect(sentOf(MessageType.GET_TUNNEL_PREREQS)).toHaveLength(1));

    await act(async () => { await result.current.handleTunnelToggle(true); });
    expect(result.current.errorCode).toBe('unknown');
    expect(result.current.error).toBe('port in use');
    expect(result.current.tunnelLoading).toBe(false);
  });

  it('never leaves the notice empty when an error ACK carries no message', async () => {
    replies[MessageType.TUNNEL_START] = async () => ({ status: 'error' });
    const { result } = renderHook(() => useTunnelStatus());
    await waitFor(() => expect(sentOf(MessageType.GET_TUNNEL_PREREQS)).toHaveLength(1));

    await act(async () => { await result.current.handleTunnelToggle(true); });
    expect(result.current.errorCode).toBe('unknown');
    expect(result.current.error).toBeTruthy();
  });

  it('reports cloudflared-missing with a real message when the install broadcast fails without one', async () => {
    const { result } = renderHook(() => useTunnelStatus());
    await waitFor(() => expect(mocks.handlers[MessageType.CLOUDFLARED_INSTALL_STATUS]).toBeDefined());

    await broadcast(MessageType.CLOUDFLARED_INSTALL_STATUS, { status: 'failed' });
    expect(result.current.errorCode).toBe('cloudflared-missing');
    expect(result.current.error).toBeTruthy();
    expect(result.current.error).not.toBe('Installation failed');
    expect(result.current.installing).toBe(false);
  });

  it('reports cloudflared-missing with a real message when the install request is rejected, and retry starts the tunnel', async () => {
    replies[MessageType.INSTALL_CLOUDFLARED] = async () => { throw new Error('offline'); };
    const { result } = renderHook(() => useTunnelStatus());
    await waitFor(() => expect(sentOf(MessageType.GET_TUNNEL_PREREQS)).toHaveLength(1));

    await act(async () => { await result.current.confirmInstallAndStart(); });
    expect(result.current.errorCode).toBe('cloudflared-missing');
    expect(result.current.error).toBeTruthy();
    expect(result.current.error).not.toBe('Installation failed');
    expect(result.current.installing).toBe(false);

    await act(async () => { await result.current.retryTunnel(); });
    expect(sentOf(MessageType.TUNNEL_START)).toHaveLength(1);
  });

  it('shows the error of a TUNNEL_STATUS broadcast with its error code', async () => {
    const { result } = renderHook(() => useTunnelStatus());
    await waitFor(() => expect(mocks.handlers[MessageType.TUNNEL_STATUS]).toBeDefined());

    await broadcast(MessageType.TUNNEL_STATUS, { enabled: false, url: null, error: 'x', errorCode: 'tunnel-exited' });
    expect(result.current.errorCode).toBe('tunnel-exited');
    expect(result.current.error).toBe('x');
    expect(result.current.tunnelLoading).toBe(false);
  });

  it('drops a stale pairing failure once the tunnel is reported stopped', async () => {
    replies[MessageType.ISSUE_TUNNEL_PAIRING] = async () => ({ status: 'error', error: 'Tunnel is not running' });
    const { result } = renderHook(() => useTunnelStatus());
    await waitFor(() => expect(mocks.handlers[MessageType.TUNNEL_STATUS]).toBeDefined());
    await act(async () => { await result.current.issuePairing(); });
    expect(result.current.errorCode).toBe('pairing-failed');

    await broadcast(MessageType.TUNNEL_STATUS, { enabled: false, url: null });
    expect(result.current.errorCode).toBeNull();
  });

  it('clears the failure when a toggle begins', async () => {
    replies[MessageType.GET_TUNNEL_STATUS] = async () => { throw new Error('down'); };
    const { result } = renderHook(() => useTunnelStatus());
    await waitFor(() => expect(result.current.errorCode).toBe('status-failed'));

    await act(async () => { await result.current.handleTunnelToggle(true); });
    expect(sentOf(MessageType.TUNNEL_START)).toHaveLength(1);
    expect(result.current.errorCode).toBeNull();
  });

  it('refreshes the status again after a reconnect', async () => {
    const { rerender } = renderHook(() => useTunnelStatus());
    await waitFor(() => expect(sentOf(MessageType.GET_TUNNEL_STATUS)).toHaveLength(1));

    mocks.connected = false;
    rerender();
    mocks.connected = true;
    rerender();
    await waitFor(() => expect(sentOf(MessageType.GET_TUNNEL_STATUS)).toHaveLength(2));
  });
});
