import { useEffect, useState } from 'react';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useSessionContext } from '@/contexts/SessionContext';
import { MessageType } from '@/shared';
import { useTranslation } from '@/i18n';
import { InputBanner } from './InputBanner';

interface JournalStatus {
  sessionId?: string;
  holding?: boolean;
  records?: number;
  message?: string;
  /** The turn or summary stopped while these records still waited; they go to a file of their own. */
  stopped?: boolean;
}

/**
 * The line above the composer while this chat's journal waits for the disk: the turn goes on and
 * nothing is lost, and the user is the one who can free the disk. It has no close button, since the
 * core takes it away when the disk works again. After a Stop that left records waiting it says so,
 * until the chat's next turn says what is true then.
 */
export function JournalStatusLine() {
  const { t } = useTranslation('chat');
  const { subscribe } = useBridgeContext();
  const { currentSessionId } = useSessionContext();
  const [status, setStatus] = useState<JournalStatus | null>(null);

  useEffect(() => {
    setStatus(null);
    return subscribe(MessageType.NATIVE_JOURNAL_STATUS, (message) => {
      const payload = (message.payload ?? {}) as JournalStatus;
      if (payload.sessionId !== currentSessionId) return;
      setStatus(payload.holding ? payload : null);
    });
  }, [currentSessionId, subscribe]);

  if (!status) return null;
  return (
    <div role="status">
      <InputBanner message={t(status.stopped ? 'journalHeldStopped' : 'journalHeld', { message: status.message ?? '', records: status.records ?? 0 })} />
    </div>
  );
}
