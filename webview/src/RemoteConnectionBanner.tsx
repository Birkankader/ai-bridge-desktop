import { useEffect, useState } from 'react';
import { useTranslation } from '@/i18n';
import { getBridge } from '@/api/bridge/Bridge';
import { REMOTE_REFUSED_EVENT } from '@/api/bridge/RemoteConnector';

const SHOW_LOST_AFTER_MS = 1_500;
const SHOW_REFUSED_FOR_MS = 6_000;

/**
 * The strip a page on a paired device shows over the app: the connection to the computer is lost, or the
 * computer refused what was just asked, and why. The reason is here so that no button has to know.
 */
export function RemoteConnectionBanner() {
  const { t } = useTranslation('settings');
  const [lost, setLost] = useState(false);
  const [refused, setRefused] = useState<string | null>(null);

  useEffect(() => {
    const bridge = getBridge();
    let timer: ReturnType<typeof setTimeout> | null = null;
    const update = (connected: boolean) => {
      if (timer) clearTimeout(timer);
      timer = null;
      if (connected) setLost(false);
      else timer = setTimeout(() => setLost(true), SHOW_LOST_AFTER_MS);
    };
    update(bridge.isConnected);
    const unsubscribe = bridge.onConnectionChange(update);
    return () => {
      if (timer) clearTimeout(timer);
      unsubscribe();
    };
  }, []);

  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | null = null;
    const onRefused = (event: Event) => {
      setRefused((event as CustomEvent<{ code: string }>).detail.code);
      if (timer) clearTimeout(timer);
      timer = setTimeout(() => setRefused(null), SHOW_REFUSED_FOR_MS);
    };
    window.addEventListener(REMOTE_REFUSED_EVENT, onRefused);
    return () => {
      if (timer) clearTimeout(timer);
      window.removeEventListener(REMOTE_REFUSED_EVENT, onRefused);
    };
  }, []);

  if (!lost && !refused) return null;
  return (
    <div
      role="status"
      className="fixed inset-x-0 top-0 z-[9999] bg-surface-overlay px-4 py-2 text-center text-sm text-text-primary shadow"
    >
      {lost ? t('remote.reconnecting') : t(`remote.refused.${refused}`)}
    </div>
  );
}
