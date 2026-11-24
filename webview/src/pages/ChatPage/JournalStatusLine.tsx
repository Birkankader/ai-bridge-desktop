import { useEffect, useState } from 'react';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useSessionContext } from '@/contexts/SessionContext';
import { MessageType } from '@/shared';
import { useTranslation } from '@/i18n';
import { readableSize } from '@/utils/displayPath';
import { InputBanner } from './InputBanner';

interface JournalStatus {
  sessionId?: string;
  holding?: boolean;
  records?: number;
  message?: string;
  /** The turn or summary stopped while these records still waited; they go to a file of their own. */
  stopped?: boolean;
  /** Little room is left on the disk that holds the chat, before it refuses a write. */
  lowSpace?: boolean;
  freeBytes?: number;
  journalBytes?: number;
}

/**
 * The line above the composer while this chat's journal waits for the disk: the turn goes on and
 * nothing is lost, and the user is the one who can free the disk. It has no close button, since the
 * core takes it away when the disk works again. After a Stop that left records waiting it says so,
 * until the chat's next turn says what is true then. Before that, while a turn runs with little room
 * left on that disk, it says how much is free and how large the journal is.
 */
export function JournalStatusLine() {
  const { t, i18n } = useTranslation('chat');
  const { subscribe } = useBridgeContext();
  const { currentSessionId } = useSessionContext();
  const [status, setStatus] = useState<JournalStatus | null>(null);

  useEffect(() => {
    setStatus(null);
    return subscribe(MessageType.NATIVE_JOURNAL_STATUS, (message) => {
      const payload = (message.payload ?? {}) as JournalStatus;
      if (payload.sessionId !== currentSessionId) return;
      setStatus(payload.holding || payload.lowSpace ? payload : null);
    });
  }, [currentSessionId, subscribe]);

  if (!status) return null;
  const size = (bytes: number) => {
    const { value, unit } = readableSize(bytes, i18n.language);
    return t('compaction.sizeWithUnit', { value, unit: t(`compaction.unit.${unit}`) });
  };
  const message = status.holding
    ? t(status.stopped ? 'journalHeldStopped' : 'journalHeld', { message: status.message ?? '', records: status.records ?? 0 })
    : t('journalLowSpace', { free: size(status.freeBytes ?? 0), journal: size(status.journalBytes ?? 0) });
  return (
    <div role="status">
      <InputBanner message={message} />
    </div>
  );
}
