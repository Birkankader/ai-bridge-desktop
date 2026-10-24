import { useEffect, useState } from 'react';
import { useBridgeContext } from '@/contexts/BridgeContext';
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
  const [dots, setDots] = useState('');
  const [elapsed, setElapsed] = useState(0);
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
    }, 500);

    return () => {
      clearInterval(interval);
      // Reset on reconnect, so the next loss does not open on the old count.
      setElapsed(0);
    };
  }, [showBanner]);

  if (!showBanner) return null;

  const message = !isOnline
    ? t('connectionLost.offline', { dots })
    : t('connectionLost.reconnecting', { dots });

  return (
    <div className="w-full z-20 border-t border-b border-state-warning-border bg-state-warning-bg px-4 py-1.5 flex items-center gap-2">
      <span className="text-state-warning-fg text-[0.8461rem]">
        {message}
      </span>
      <span className="text-state-warning-fg text-[0.8461rem] opacity-70 tabular-nums" dir="ltr" data-testid="connection-lost-elapsed">
        {formatElapsed(elapsed)}
      </span>
    </div>
  );
}
