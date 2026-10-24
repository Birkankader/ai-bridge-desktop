import { useEffect, useState } from 'react';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useReconnectStatus } from '@/hooks/useReconnectStatus';
import { useTranslation } from '@/i18n';

function useOnlineStatus() {
  const [isOnline, setIsOnline] = useState(navigator.onLine);

  useEffect(() => {
    const goOnline = () => setIsOnline(true);
    const goOffline = () => setIsOnline(false);

    window.addEventListener('online', goOnline);
    window.addEventListener('offline', goOffline);

    return () => {
      window.removeEventListener('online', goOnline);
      window.removeEventListener('offline', goOffline);
    };
  }, []);

  return isOnline;
}

/** `m:ss` (or `h:mm:ss`) — digits and colons only, so it needs no translation. */
export function formatElapsed(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const seconds = String(total % 60).padStart(2, '0');
  return hours > 0 ? `${hours}:${String(minutes).padStart(2, '0')}:${seconds}` : `${minutes}:${seconds}`;
}

export function ConnectionLostBanner() {
  const { isConnected } = useBridgeContext();
  const isOnline = useOnlineStatus();
  const { status, retryNow } = useReconnectStatus();
  const [dots, setDots] = useState('');
  const [elapsed, setElapsed] = useState(0);
  // Drives the countdown. The 500 ms tick below keeps it fresh; a new schedule refreshes it at once.
  const [now, setNow] = useState(() => Date.now());
  const { t } = useTranslation('chat');

  const showBanner = !isConnected || !isOnline;

  useEffect(() => {
    if (!showBanner) return;

    // How long the chat has been unreachable: a 3-second blip and a backend that
    // has been gone for minutes call for different reactions from the reader.
    const lostAt = Date.now();
    const interval = setInterval(() => {
      setDots((prev) => (prev.length >= 3 ? '' : prev + '.'));
      setElapsed(Date.now() - lostAt);
      setNow(Date.now());
    }, 500);

    return () => {
      clearInterval(interval);
      // Reset on reconnect, so the next loss does not open on the old count.
      setElapsed(0);
    };
  }, [showBanner]);

  // A new retry was just scheduled: do not count down from a clock that is up to 500 ms old.
  useEffect(() => {
    setNow(Date.now());
  }, [status.nextAttemptAt]);

  if (!showBanner) return null;

  let message: string;
  if (!isOnline) {
    message = t('connectionLost.offline', { dots });
  } else if (!isConnected && status.nextAttemptAt !== null && !status.connecting) {
    // Never "0s": the attempt is still ahead of us until the status says it started.
    const seconds = Math.max(1, Math.ceil((status.nextAttemptAt - now) / 1000));
    message = t('connectionLost.retryingIn', { seconds });
  } else {
    message = t('connectionLost.reconnecting', { dots });
  }

  return (
    <div className="w-full z-20 border-t border-b border-state-warning-border bg-state-warning-bg px-4 py-1.5 flex items-center gap-2">
      <span className="text-state-warning-fg text-[0.8461rem] tabular-nums">
        {message}
      </span>
      <span className="text-state-warning-fg text-[0.8461rem] opacity-70 tabular-nums" dir="ltr" data-testid="connection-lost-elapsed">
        {formatElapsed(elapsed)}
      </span>
      {!isConnected && (
        <button
          type="button"
          onClick={() => retryNow()}
          disabled={status.connecting}
          className="ms-auto underline text-state-warning-fg text-[0.8461rem] disabled:opacity-50"
        >
          {t('connectionLost.retryNow')}
        </button>
      )}
    </div>
  );
}
