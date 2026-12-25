import { useEffect, useState } from 'react';
import { ConcurrentChatsSelect } from '@/components/RuntimeResources/ConcurrentChatsSelect';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useTranslation } from '@/i18n';
import { MessageType, type RuntimeTaskSnapshot } from '@/shared';
import { SettingRow } from '../common';

/**
 * How many chats may work at once; the next one waits in the queue. The core keeps the limit itself,
 * not settings.js, so it is asked for here and followed while the resources drawer or another window
 * changes it. The agents a chat starts have a limit of their own (Agents & models).
 */
export function ConcurrentChatsRow() {
  const { t } = useTranslation('aibridge');
  const { send, subscribe, isConnected } = useBridgeContext();
  const [limit, setLimit] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!isConnected) return;
    let alive = true;
    const unsubscribe = subscribe(MessageType.TASK_QUEUE_CHANGED, (message) => {
      if (typeof message.payload?.limit === 'number') setLimit(message.payload.limit);
    });
    send<RuntimeTaskSnapshot>(MessageType.GET_RUNTIME_TASKS)
      .then((snapshot) => { if (alive) setLimit(snapshot.limit); })
      .catch((reason: unknown) => { if (alive) setError(reason instanceof Error ? reason.message : String(reason)); });
    return () => { alive = false; unsubscribe(); };
  }, [isConnected, send, subscribe]);

  return (
    <SettingRow label={t('runtime.limit')} description={error
      ? <span role="alert" className="text-state-error-fg">{error}</span>
      : t('runtime.limitDescription')}>
      {limit !== null && <ConcurrentChatsSelect limit={limit} onSaved={setLimit} onError={setError} />}
    </SettingRow>
  );
}
