import { useState, useEffect, useCallback, useRef } from 'react';
import { useBridge } from './useBridge';
import type { TunnelErrorCode, TunnelUiErrorCode } from './tunnelError';
import { buildRemotePairUrl } from './buildRemotePairUrl';
import { MessageType } from '@/shared';
import { i18n } from '@/i18n';

/** Which request "Try again" repeats: always the one that failed last. */
type TunnelRetryAction = 'start' | 'stop' | 'refresh' | 'sleep-on' | 'sleep-off' | 'pairing';

interface TunnelFailure {
  code: TunnelUiErrorCode;
  message: string;
}

type Send = ReturnType<typeof useBridge>['send'];

const errorMessage = (error: unknown): string => (error instanceof Error ? error.message : String(error));

/** A tunnel ACK as this hook reads it. An error ACK carries only `status` and `error`. */
type TunnelAck<T = object> = T & { status?: string; error?: unknown };

/** The backend sends an ACK bare or wrapped in `payload`; `res?.payload ?? res` reads either. */
type TunnelReply<T = object> = TunnelAck<T> & { payload?: TunnelAck<T> };

/** The ACK's own error text, or `fallback` so a failure never carries an empty message. */
const ackError = (ack: { error?: unknown } | undefined, fallback: string): string =>
  typeof ack?.error === 'string' && ack.error ? ack.error : fallback;

/**
 * Send a request and report how it went: `null` on success, otherwise the failure
 * message (a rejected request, or an ACK with `status: 'error'`).
 */
async function requestFailure(
  send: Send,
  type: MessageType,
  payload: Record<string, unknown> = {},
  fallback = `${type} failed`,
): Promise<string | null> {
  try {
    const res = await send<TunnelReply | undefined>(type, payload);
    const ack = res?.payload ?? res;
    return ack?.status === 'error' ? ackError(ack, fallback) : null;
  } catch (error) {
    return errorMessage(error);
  }
}

/** One of the two reads of the initial status fetch. */
type ReadResult<T> = { ok: true; ack: TunnelAck<T> } | { ok: false; failure: string };

async function readStatus<T>(send: Send, type: MessageType): Promise<ReadResult<T>> {
  try {
    const res = await send<TunnelReply<T> | undefined>(type, {});
    const ack = res?.payload ?? res;
    return ack?.status === 'ok' ? { ok: true, ack } : { ok: false, failure: ackError(ack, `${type} failed`) };
  } catch (error) {
    return { ok: false, failure: errorMessage(error) };
  }
}

interface TunnelStatus {
  tunnelEnabled: boolean;
  tunnelUrl: string | null;
  tunnelLoading: boolean;
  /**
   * The QR pairing URL for the running tunnel, or null until issued. Built as
   * `<tunnel>/<current session path>?...&pair=<code>` so the scanning device opens
   * the same session the user is viewing. Carries a short-lived single-use pairing
   * code — NEVER the auth token. Rotated by issuePairing().
   */
  pairUrl: string | null;
  /** True while a fresh pairing code is being issued. */
  pairLoading: boolean;
  /** Issue (or rotate) a fresh single-use pairing code and refresh pairUrl. */
  issuePairing: () => Promise<void>;
  /** null until the prerequisite probe returns; false means cloudflared is missing. */
  cloudflaredAvailable: boolean | null;
  /** true when the user toggled on but cloudflared must be installed first. */
  awaitingInstallConsent: boolean;
  /** true while cloudflared is being installed after the user consented. */
  installing: boolean;
  preventSleep: boolean;
  sleepLoading: boolean;
  /** Message of the last failure; null when nothing failed. */
  error: string | null;
  /**
   * What kind of failure it was: a backend {@link TunnelErrorCode}, or a
   * webview-side request failure ('status-failed', 'stop-failed', 'sleep-failed',
   * 'pairing-failed'). The notice maps it to translated guidance.
   */
  errorCode: TunnelUiErrorCode | null;
  handleTunnelToggle: (checked: boolean) => Promise<void>;
  handleSleepToggle: (checked: boolean) => Promise<void>;
  confirmInstallAndStart: () => Promise<void>;
  cancelInstall: () => void;
  /** Repeat the action that failed last (start, stop, status read, sleep toggle or pairing). */
  retryTunnel: () => Promise<void>;
}

export function useTunnelStatus(): TunnelStatus {
  const { send, subscribe, isConnected } = useBridge();

  const [tunnelEnabled, setTunnelEnabled] = useState(false);
  const [tunnelUrl, setTunnelUrl] = useState<string | null>(null);
  const [tunnelLoading, setTunnelLoading] = useState(false);
  const [cloudflaredAvailable, setCloudflaredAvailable] = useState<boolean | null>(null);
  const [awaitingInstallConsent, setAwaitingInstallConsent] = useState(false);
  const [installing, setInstalling] = useState(false);
  const [preventSleep, setPreventSleep] = useState(false);
  const [sleepLoading, setSleepLoading] = useState(false);
  const [failure, setFailure] = useState<TunnelFailure | null>(null);
  const retryActionRef = useRef<TunnelRetryAction>('start');
  const [pairUrl, setPairUrl] = useState<string | null>(null);
  const [pairLoading, setPairLoading] = useState(false);

  const fail = useCallback((code: TunnelUiErrorCode, message: string, retry: TunnelRetryAction) => {
    console.warn('[useTunnelStatus]', code, message);
    retryActionRef.current = retry;
    // The notice is keyed on a non-empty message, so never store an empty one.
    setFailure({ code, message: message || code });
  }, []);

  // Issue (or rotate) a single-use pairing code and refresh the QR pairing URL.
  // Only valid while the tunnel is running. A failure is reported as 'pairing-failed'
  // (the QR stays absent and the notice offers "Try again"). It must not change this
  // callback's identity: the modal's auto-issue effect depends on it.
  const issuePairing = useCallback(async () => {
    setPairLoading(true);
    setFailure((f) => (f?.code === 'pairing-failed' ? null : f));
    try {
      const res = await send<TunnelReply<{ pairUrl?: unknown }> | undefined>(MessageType.ISSUE_TUNNEL_PAIRING, {});
      const p = res?.payload ?? res;
      if (p?.status === 'ok' && typeof p.pairUrl === 'string') {
        // The backend returns `<tunnelOrigin>/?pair=<code>` (root path). Rebuild it
        // onto the desktop's current session location so the scanning device opens
        // the SAME session, not the project list. Token is never carried.
        setPairUrl(buildRemotePairUrl(p.pairUrl, window.location.href));
      } else {
        fail('pairing-failed', ackError(p, `${MessageType.ISSUE_TUNNEL_PAIRING} failed`), 'pairing');
      }
    } catch (error) {
      fail('pairing-failed', errorMessage(error), 'pairing');
    } finally {
      setPairLoading(false);
    }
  }, [send, fail]);

  // Start the tunnel unconditionally (caller has ensured cloudflared exists).
  const startTunnelNow = useCallback(async () => {
    setTunnelLoading(true);
    const unknownDetail = i18n.t('common:tunnelStatusNotice.errors.unknown.detail');
    let message: string | null;
    try {
      const res = await send<TunnelReply | undefined>(MessageType.TUNNEL_START, { port: Number(window.location.port) || 80 });
      const ack = res?.payload ?? res;
      // An error ACK carries the backend's own message; keep it.
      message = ack?.status === 'error' ? ackError(ack, unknownDetail) : null;
    } catch (error) {
      // A rejected request is transport noise ("No bridge available", a timeout): the console
      // gets it, the user gets the translated generic text.
      console.warn('[useTunnelStatus] TUNNEL_START rejected', error);
      message = unknownDetail;
    }
    if (message !== null) {
      fail('unknown', message, 'start');
      setTunnelLoading(false);
    }
  }, [send, fail]);

  // Read the tunnel status and the prerequisites (cloudflared availability, so the
  // UI can warn/ask upfront). Each half applies on its own; a failure of either is
  // reported as 'status-failed'.
  const refresh = useCallback(async () => {
    const [status, prereqs] = await Promise.all([
      readStatus<{ tunnel: { enabled: boolean; url?: string | null }; sleepGuard: { enabled: boolean } }>(send, MessageType.GET_TUNNEL_STATUS),
      readStatus<{ cloudflaredAvailable?: unknown }>(send, MessageType.GET_TUNNEL_PREREQS),
    ]);
    if (status.ok) {
      setTunnelEnabled(status.ack.tunnel.enabled);
      setTunnelUrl(status.ack.tunnel.url ?? null);
      setPreventSleep(status.ack.sleepGuard.enabled);
    }
    if (prereqs.ok) setCloudflaredAvailable(Boolean(prereqs.ack.cloudflaredAvailable));
    const failed = !status.ok ? status : !prereqs.ok ? prereqs : null;
    if (failed) fail('status-failed', failed.failure, 'refresh');
    else setFailure((f) => (f?.code === 'status-failed' ? null : f));
  }, [send, fail]);

  // Wait for the connection: a mount while disconnected must not report a spurious
  // error (the connection banner owns that state), and a reconnect refetches.
  useEffect(() => {
    if (isConnected) void refresh();
  }, [isConnected, refresh]);

  // Subscribe to broadcast updates
  useEffect(() => {
    const unsubTunnel = subscribe(MessageType.TUNNEL_STATUS, (msg) => {
      const p = msg.payload as Record<string, unknown>;
      const enabled = p.enabled as boolean;
      setTunnelEnabled(enabled);
      setTunnelUrl(p.url as string | null);
      setTunnelLoading(false);
      if (!enabled) {
        // A stopped tunnel invalidates any pairing URL (the code is dead anyway),
        // and with it a pairing failure that would otherwise outlive the tunnel.
        setPairUrl(null);
        setFailure((f) => (f?.code === 'pairing-failed' ? null : f));
      }
      if (p.error) fail((p.errorCode as TunnelErrorCode) ?? 'unknown', p.error as string, 'start');
    });
    const unsubInstall = subscribe(MessageType.CLOUDFLARED_INSTALL_STATUS, (msg) => {
      const p = msg.payload as Record<string, unknown>;
      setInstalling(false);
      if (p.status === 'installed') {
        setCloudflaredAvailable(true);
        void startTunnelNow();
      } else {
        // The guidance for this code ignores the message; it is kept for the log.
        fail(
          'cloudflared-missing',
          (p.error as string) || i18n.t('common:tunnelStatusNotice.errors.cloudflaredMissing.title'),
          'start',
        );
      }
    });
    const unsubSleep = subscribe(MessageType.SLEEP_GUARD_STATUS, (msg) => {
      const p = msg.payload as Record<string, unknown>;
      setPreventSleep(p.enabled as boolean);
      setSleepLoading(false);
    });
    return () => { unsubTunnel(); unsubInstall(); unsubSleep(); };
  }, [subscribe, startTunnelNow, fail]);

  const handleTunnelToggle = useCallback(async (checked: boolean) => {
    setFailure(null);
    if (checked) {
      // Missing cloudflared → ask for install consent instead of starting.
      if (cloudflaredAvailable === false) {
        setAwaitingInstallConsent(true);
        return;
      }
      await startTunnelNow();
    } else {
      setAwaitingInstallConsent(false);
      // Closing the tunnel must never depend on releasing the sleep guard: a guard that
      // cannot be released (e.g. a failing powercfg) would otherwise leave the backend
      // exposed with no way to close it. So the tunnel is always stopped, and a guard
      // failure is reported afterwards. A stop failure takes precedence (the tunnel is
      // still open), and its "Try again" repeats the stop.
      const sleepMessage = preventSleep ? await requestFailure(send, MessageType.SLEEP_GUARD_DISABLE) : null;
      const stopMessage = await requestFailure(send, MessageType.TUNNEL_STOP);
      if (stopMessage !== null) fail('stop-failed', stopMessage, 'stop');
      else if (sleepMessage !== null) fail('sleep-failed', sleepMessage, 'sleep-off');
    }
  }, [cloudflaredAvailable, startTunnelNow, preventSleep, send, fail]);

  const confirmInstallAndStart = useCallback(async () => {
    setAwaitingInstallConsent(false);
    setFailure(null);
    setInstalling(true);
    // Outcome arrives via the CLOUDFLARED_INSTALL_STATUS broadcast, which then
    // starts the tunnel on success.
    const message = await requestFailure(send, MessageType.INSTALL_CLOUDFLARED);
    if (message !== null) {
      setInstalling(false);
      fail('cloudflared-missing', message, 'start');
    }
  }, [send, fail]);

  const cancelInstall = useCallback(() => {
    setAwaitingInstallConsent(false);
  }, []);

  const handleSleepToggle = useCallback(async (checked: boolean) => {
    setFailure(null);
    if (checked) {
      setSleepLoading(true);
      const message = await requestFailure(send, MessageType.SLEEP_GUARD_ENABLE);
      if (message !== null) {
        fail('sleep-failed', message, 'sleep-on');
        setSleepLoading(false);
      }
    } else {
      const message = await requestFailure(send, MessageType.SLEEP_GUARD_DISABLE);
      if (message !== null) fail('sleep-failed', message, 'sleep-off');
    }
  }, [send, fail]);

  // "Try again" repeats whatever failed last, not always the tunnel start.
  const retryTunnel = useCallback(async () => {
    const action = retryActionRef.current;
    retryActionRef.current = 'start';
    setFailure(null);
    switch (action) {
      case 'start': return handleTunnelToggle(true);
      case 'stop': return handleTunnelToggle(false);
      case 'refresh': return refresh();
      case 'sleep-on': return handleSleepToggle(true);
      case 'sleep-off': return handleSleepToggle(false);
      case 'pairing': return issuePairing();
    }
  }, [handleTunnelToggle, refresh, handleSleepToggle, issuePairing]);

  return {
    tunnelEnabled,
    tunnelUrl,
    tunnelLoading,
    pairUrl,
    pairLoading,
    issuePairing,
    cloudflaredAvailable,
    awaitingInstallConsent,
    installing,
    preventSleep,
    sleepLoading,
    error: failure?.message ?? null,
    errorCode: failure?.code ?? null,
    handleTunnelToggle,
    handleSleepToggle,
    confirmInstallAndStart,
    cancelInstall,
    retryTunnel,
  };
}
