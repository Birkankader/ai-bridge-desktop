import { useState } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import toast from 'react-hot-toast';
import { useBridge } from '@/hooks/useBridge';
import { useTranslation } from '@/i18n';
import { MessageType } from '@/shared';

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
const QUIET = 'rounded border border-border-default px-2 py-0.5 text-xs text-text-primary hover:bg-surface-hover disabled:opacity-50';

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
    <section aria-label={t('worklogs.title')} className="mx-4 mt-3 rounded-lg border border-border-default bg-surface-raised p-3">
      <h2 className="text-xs font-semibold text-text-secondary">{t('worklogs.title')}</h2>
      <p className="mt-0.5 text-[11px] text-text-tertiary">{t('worklogs.hint')}</p>
      <ul className="mt-2 space-y-1">
        {drafts.map(draft => (
          <li key={draft.id} data-worklog-draft={draft.id} className="flex flex-wrap items-center gap-x-3 gap-y-1 text-sm">
            <span className="font-mono text-xs text-text-primary">{draft.key}</span>
            <span className="text-text-primary">{draft.timeSpent}</span>
            <span className="text-text-secondary">{draft.date}</span>
            <span className="min-w-0 flex-1 truncate text-text-secondary" title={draft.comment}>{draft.comment}</span>
            <button type="button" className={QUIET} disabled={busy !== null} onClick={() => void act(MessageType.CREATE_JIRA_WORKLOG, draft, t('worklogs.added', { key: draft.key, timeSpent: draft.timeSpent }))}>
              {t('worklogs.add')}
            </button>
            <button type="button" className={QUIET} disabled={busy !== null} onClick={() => void act(MessageType.DELETE_JIRA_WORKLOG_DRAFT, draft)}>
              {t('worklogs.discard')}
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}
