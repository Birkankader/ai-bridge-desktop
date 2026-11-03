import { useMemo, useState } from 'react';
import { useTranslation } from '@/i18n';
import type { EngineEvent, EngineEventEnvelope } from '@/shared';

type Decline = Extract<EngineEvent, { type: 'unattended_decline' }>;
export interface DeclineRow extends Decline {
  seq: number;
}

const SHOWN = 5;

/**
 * What was declined with nobody there (a goal's question, a headless run's approvals) since the user
 * last sent something themselves. A turn the user started means they have been here since.
 */
export function declinesSinceTheUser(messages: readonly { nativeEvents?: EngineEventEnvelope[] }[]): DeclineRow[] {
  let rows: DeclineRow[] = [];
  for (const message of messages) {
    for (const { event, seq } of message.nativeEvents ?? []) {
      if (event.type === 'turn_started' && !event.origin) rows = [];
      else if (event.type === 'unattended_decline') rows.push({ ...event, seq });
    }
  }
  return rows;
}

/** A compact list above the composer, for the user's return. The journal keeps the full record. */
export function UnattendedDeclines({ messages }: { messages: readonly { nativeEvents?: EngineEventEnvelope[] }[] }) {
  const { t } = useTranslation('chat');
  const [dismissed, setDismissed] = useState(0);
  const rows = useMemo(() => declinesSinceTheUser(messages), [messages]);
  const last = rows[rows.length - 1]?.seq ?? 0;
  if (rows.length === 0 || last <= dismissed) return null;
  return (
    <div data-unattended-declines role="status" className="py-1 text-[1.0385rem]">
      <div className="flex min-h-[28px] items-center gap-2 px-2 text-text-secondary">
        <span className="min-w-0 flex-1 truncate font-medium text-text-primary">{t('unattended.title', { count: rows.length })}</span>
        <button
          type="button"
          className="shrink-0 rounded px-1.5 text-[0.923rem] text-text-secondary hover:bg-surface-hover hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
          onClick={() => setDismissed(last)}
        >
          {t('unattended.dismiss')}
        </button>
      </div>
      <ul className="m-0 list-none px-2 text-[0.923rem] text-text-tertiary">
        {rows.slice(0, SHOWN).map(row => (
          <li key={row.seq} className="truncate" title={row.target}>
            <span className="font-mono">{row.name}</span>{row.target ? ` · ${row.target}` : ''}
          </li>
        ))}
        {rows.length > SHOWN && <li>{t('unattended.more', { count: rows.length - SHOWN })}</li>}
      </ul>
    </div>
  );
}
