import { useState } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import toast from 'react-hot-toast';
import { useBridge } from '@/hooks/useBridge';
import { useTranslation } from '@/i18n';
import { MessageType } from '@/shared';
import { BTN_LINE, BTN_QUIET } from './boardLook';

/** A worklog a chat proposed with `jira_propose_worklog`. It is not in Jira. */
export interface WorklogDraft {
  id: string;
  key: string;
  timeSpent: string;
  date: string;
  comment?: string;
  sessionId?: string;
  proposedAt?: string;
}

const QUERY_KEY = [MessageType.GET_JIRA_WORKLOG_DRAFTS];

/**
 * The worklogs chats proposed, waiting for the user's yes. **Add** writes one to Jira as it was
 * proposed; **Discard** drops it. Nothing reaches Jira without one of these clicks. Drawn only
 * while something waits.
 */
export function WorklogDrafts() {
  const { t } = useTranslation('board');
  const { send, isConnected } = useBridge();
  const client = useQueryClient();
  const [busy, setBusy] = useState<string | null>(null);
  const query = useQuery({
    queryKey: QUERY_KEY,
    enabled: isConnected,
    // A chat proposes while this page is open; the page is not told, so it asks.
    refetchInterval: 30_000,
    queryFn: () => send<{ worklogs: WorklogDraft[] }>(MessageType.GET_JIRA_WORKLOG_DRAFTS, {}).then(answer => answer.worklogs ?? []),
  });
  const drafts = query.data ?? [];
  if (drafts.length === 0) return null;

  const act = async (type: MessageType, draft: WorklogDraft, done?: string) => {
    setBusy(draft.id);
    try {
      const answer = await send<{ worklogs: WorklogDraft[] }>(type, { id: draft.id });
      client.setQueryData(QUERY_KEY, answer.worklogs ?? []);
      if (done) toast.success(done);
    } catch (error) {
      toast.error(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(null);
    }
  };

  return (
    <section aria-label={t('worklogs.title')} className="board-waiting mx-4 mb-2.5 shrink-0">
      <div className="flex flex-wrap items-baseline gap-x-3 gap-y-0.5 pb-2 pe-3 ps-4 pt-2.5">
        <h2 className="text-[13px] font-semibold text-text-primary">{t('worklogs.title')}</h2>
        <p className="text-[11px] text-text-tertiary">{t('worklogs.hint')}</p>
      </div>
      <ul className="border-t border-border-subtle">
        {drafts.map(draft => (
          <li key={draft.id} data-worklog-draft={draft.id} className="flex flex-wrap items-center gap-x-3 gap-y-1 py-1.5 pe-2 ps-4 text-[13px]">
            <span className="board-card__key min-w-[64px]">{draft.key}</span>
            <span className="min-w-[52px] font-semibold text-text-primary">{draft.timeSpent}</span>
            <span className="text-[0.9231rem] text-text-secondary">{draft.date}</span>
            <span className="min-w-0 flex-1 truncate text-text-secondary" title={draft.comment}>{draft.comment}</span>
            <span className="flex shrink-0 items-center gap-1">
              <button type="button" className={BTN_LINE} disabled={busy !== null} onClick={() => void act(MessageType.CREATE_JIRA_WORKLOG, draft, t('worklogs.added', { key: draft.key, timeSpent: draft.timeSpent }))}>
                {t('worklogs.add')}
              </button>
              <button type="button" className={BTN_QUIET} disabled={busy !== null} onClick={() => void act(MessageType.DELETE_JIRA_WORKLOG_DRAFT, draft)}>
                {t('worklogs.discard')}
              </button>
            </span>
          </li>
        ))}
      </ul>
    </section>
  );
}
