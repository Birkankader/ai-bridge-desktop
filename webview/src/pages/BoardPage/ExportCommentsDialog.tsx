import { useMemo, useState } from 'react';
import toast from 'react-hot-toast';
import { DIALOG_REQUEST_TIMEOUT_MS } from '@/api/bridge/Bridge';
import { Dialog } from '@/components/Dialog';
import { useBridge } from '@/hooks/useBridge';
import { useTranslation } from '@/i18n';
import { MessageType, type BitbucketPullRequest } from '@/shared';
import { commentDocument, entryDate, severityLabel, type ExportEntry } from './commentExport';
import type { Review } from './reviewDrafts';
import { messageOf, type PullRequestRef } from './useWork';
import { Button } from '@/components/Button';

type ExportAnswer = { status: 'saved'; path: string } | { status: 'cancelled' } | { status: 'error'; error?: string };

/** One comment, reply or draft with its tick box, in the export and the fix dialogs. */
export function EntryRow({ entry, checked, onChange, language }: { entry: ExportEntry; checked: boolean; onChange: (checked: boolean) => void; language: string }) {
  const { t } = useTranslation('board');
  const place = entry.path ? (entry.line ? `${entry.path}:${entry.line}` : entry.path) : null;
  return (
    <li style={{ paddingInlineStart: `${Math.min(entry.depth, 4) * 18}px` }}>
      <label className="flex cursor-pointer items-start gap-2.5 rounded-lg px-2 py-2 hover:bg-surface-hover" data-export-entry={entry.id}>
        <input type="checkbox" className="mt-0.5 shrink-0" checked={checked} onChange={event => onChange(event.target.checked)} />
        <span className="min-w-0 flex-1">
          <span className="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-caption text-text-tertiary">
            <span className="font-medium text-text-secondary">{entry.author}</span>
            <span>{entryDate(entry.date, language)}</span>
            {place && <span className="font-mono" dir="ltr">{place}</span>}
            {entry.severity && <span className="board-chip text-caption">{severityLabel(t, entry.severity)}</span>}
            {entry.posted && <span className="text-state-success-fg">{t('review.posted')}</span>}
            {!entry.posted && entry.said && <span className="text-state-success-fg">{t('export.said')}</span>}
            {entry.resolved && entry.depth === 0 && <span className="board-chip text-caption">{t('fix.resolved')}</span>}
          </span>
          <span className="mt-0.5 line-clamp-3 block whitespace-pre-wrap break-words text-sm text-text-primary">{entry.text}</span>
        </span>
      </label>
    </li>
  );
}

/**
 * Tick the pull request's comments (Bitbucket's, replies included, and the review's drafts as this
 * window holds them) and save the ticked ones as one PDF where the system's save dialog says. The
 * core lays out the PDF; nothing goes to Bitbucket.
 */
export function ExportCommentsDialog({ pullRequestRef, pullRequest, url, review, entries, onClose }: {
  pullRequestRef: PullRequestRef;
  pullRequest: BitbucketPullRequest;
  url: string | null;
  review: Review | null;
  entries: ExportEntry[];
  onClose: () => void;
}) {
  const { t, i18n } = useTranslation('board');
  const { send } = useBridge();
  const [chosen, setChosen] = useState<Set<string>>(() => new Set(entries.map(entry => entry.id)));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const comments = useMemo(() => entries.filter(entry => entry.kind === 'comment'), [entries]);
  const drafts = useMemo(() => entries.filter(entry => entry.kind === 'draft'), [entries]);
  const count = entries.filter(entry => chosen.has(entry.id)).length;

  const toggle = (id: string, on: boolean) => setChosen(current => {
    const next = new Set(current);
    if (on) next.add(id); else next.delete(id);
    return next;
  });
  const exportChosen = async () => {
    setBusy(true);
    setError('');
    try {
      const payload = commentDocument({ t, language: i18n.language, ref: pullRequestRef, pullRequest, url, review, entries, chosen, now: new Date() });
      const answer = await send<ExportAnswer>(MessageType.EXPORT_BITBUCKET_PULL_REQUEST_COMMENTS, payload, { timeout: DIALOG_REQUEST_TIMEOUT_MS });
      if (answer?.status === 'saved') {
        toast.success(t('export.saved', { path: answer.path }));
        onClose();
      } else if (answer?.status !== 'cancelled') {
        setError(answer?.status === 'error' && answer.error ? answer.error : t('export.failed'));
      }
    } catch (caught) {
      setError(messageOf(caught));
    } finally {
      setBusy(false);
    }
  };

  const group = (heading: string, list: ExportEntry[]) => list.length > 0 && (
    <section aria-label={heading}>
      <h3 className="board-label mb-1">{heading}</h3>
      <ul className="space-y-0.5">
        {list.map(entry => <EntryRow key={entry.id} entry={entry} checked={chosen.has(entry.id)} onChange={on => toggle(entry.id, on)} language={i18n.language} />)}
      </ul>
    </section>
  );

  return (
    <Dialog label={t('export.title')} onClose={onClose} className="flex !max-h-full w-[min(640px,100%)] flex-col">
      <div className="board-dialog">
        <div className="board-dialog__head">
          <div className="min-w-0 flex-1">
            <h2 className="board-dialog__title">{t('export.title')}</h2>
            <p className="mt-1 text-caption text-text-secondary">{t('export.hint')}</p>
          </div>
        </div>
        <div className="board-dialog__body space-y-4">
          {entries.length === 0 && <p className="text-sm text-text-tertiary">{t('export.none')}</p>}
          {entries.length > 0 && (
            <div className="flex flex-wrap items-center gap-2">
              <Button variant="quiet" onClick={() => setChosen(new Set(entries.map(entry => entry.id)))} disabled={count === entries.length}>{t('export.all')}</Button>
              <Button variant="quiet" onClick={() => setChosen(new Set())} disabled={count === 0}>{t('export.noneChosen')}</Button>
              <span className="text-caption text-text-tertiary" aria-live="polite">{t('export.chosenCount', { n: count, total: entries.length })}</span>
            </div>
          )}
          {group(t('export.commentsGroup'), comments)}
          {group(t('export.draftsGroup'), drafts)}
          {error && <p role="alert" className="board-note whitespace-pre-wrap px-3 py-2 text-base" data-tone="blocked">{error}</p>}
        </div>
        <div className="board-dialog__foot justify-end">
          <Button variant="quiet" size="lg" onClick={onClose}>{t('cancel')}</Button>
          <Button variant="primary" size="lg" onClick={() => void exportChosen()} disabled={busy || count === 0}>
            {busy ? t('export.exporting') : t('export.export', { n: count })}
          </Button>
        </div>
      </div>
    </Dialog>
  );
}
