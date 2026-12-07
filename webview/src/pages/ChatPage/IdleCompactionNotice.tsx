import { useMemo, useState } from 'react';
import { useTranslation } from '@/i18n';
import type { EngineEvent, EngineEventEnvelope } from '@/shared';
import { InputBanner } from './InputBanner';

type Committed = Extract<EngineEvent, { type: 'compaction_committed' }>;
export interface AwaySummary {
  event: Committed;
  seq: number;
  sessionId: string;
}

/**
 * The summary the core made while the user was away (`trigger: idle`), when the user has sent exactly
 * one message of their own since: the message that brought them back. A second one means they have
 * read it already, or never needed to.
 */
export function summaryWhileAway(messages: readonly { nativeEvents?: EngineEventEnvelope[] }[]): AwaySummary | null {
  let found: AwaySummary | null = null;
  let sent = 0;
  for (const message of messages) {
    for (const { event, seq, sessionId } of message.nativeEvents ?? []) {
      if (event.type === 'compaction_committed') {
        found = event.trigger === 'idle' ? { event, seq, sessionId } : null;
        sent = 0;
      } else if (event.type === 'turn_started' && !event.origin && found) {
        sent += 1;
      }
    }
  }
  return found && sent === 1 ? found : null;
}

/** The line above the composer after the user comes back: what was summarized while they were away. */
export function IdleCompactionNotice({ messages }: { messages: readonly { nativeEvents?: EngineEventEnvelope[] }[] }) {
  const { t } = useTranslation('chat');
  // A seq means something only in its own chat: the window keeps this when it shows another one.
  const [dismissed, setDismissed] = useState<{ sessionId: string; seq: number } | null>(null);
  const away = useMemo(() => summaryWhileAway(messages), [messages]);
  if (!away || (dismissed?.sessionId === away.sessionId && dismissed.seq === away.seq)) return null;
  return (
    <div data-idle-compaction role="status">
      <InputBanner
        message={t('compaction.whileAway', {
          compacted: away.event.compactedTurnCount,
          retained: away.event.retainedTurnCount,
        })}
        onClose={() => setDismissed({ sessionId: away.sessionId, seq: away.seq })}
      />
    </div>
  );
}
