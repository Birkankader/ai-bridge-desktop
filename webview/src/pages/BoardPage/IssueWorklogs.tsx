import { useId, useState, type FormEvent } from 'react';
import toast from 'react-hot-toast';
import { useTranslation } from '@/i18n';
import type { JiraTimeTracking, JiraWorklog } from '@/shared';
import { LoadingStatus } from './BoardSkeletons';
import { BTN_LINE, BTN_PRIMARY, BTN_QUIET, FIELD } from './boardLook';
import { GrowingTextarea } from './GrowingTextarea';
import { Avatar } from './ReviewMarks';
import { useBoardActions, useWorklogs } from './useBoard';

/**
 * Jira's own duration text, as the core takes it: one to four parts of a whole number and `w`,
 * `d`, `h` or `m`, separated by spaces (`2h`, `1h 30m`). The core checks it again.
 */
export function isTimeSpent(text: string): boolean {
  const parts = text.trim().split(/\s+/).filter(Boolean);
  return parts.length > 0 && parts.length <= 4
    && parts.every(part => /^\d{1,4}[wdhm]$/.test(part) && Number.parseInt(part, 10) > 0);
}

/** Today in the user's own time zone, as `YYYY-MM-DD`. */
export function today(now: Date = new Date()): string {
  const pad = (value: number) => String(value).padStart(2, '0');
  return `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
}

function day(started: string | undefined, language: string): string {
  if (!started) return '—';
  const date = new Date(started);
  return Number.isNaN(date.getTime()) ? started.slice(0, 10) : date.toLocaleDateString(language);
}

/** Newest work first; a worklog without a readable start goes last. */
function newestFirst(worklogs: JiraWorklog[]): JiraWorklog[] {
  const at = (log: JiraWorklog) => {
    const time = log.started ? Date.parse(log.started) : Number.NaN;
    return Number.isNaN(time) ? -Infinity : time;
  };
  return [...worklogs].sort((a, b) => at(b) - at(a));
}

/**
 * The issue's worklogs and a form to add one. **Log work** opens the form: the time spent in
 * Jira's own format, the day worked (today unless changed) and an optional description. **Add to
 * Jira** sends it as one request, and the list and the issue's time tracking are read from Jira
 * again. Nothing is sent before that click. A worklog is changed or removed on the issue's page.
 */
export function IssueWorklogs({ issueKey, timetracking }: { issueKey: string; timetracking?: JiraTimeTracking }) {
  const { t, i18n } = useTranslation('board');
  const actions = useBoardActions();
  const query = useWorklogs(issueKey);
  const id = useId();
  const [open, setOpen] = useState(false);
  const [timeSpent, setTimeSpent] = useState('');
  const [date, setDate] = useState(today);
  const [comment, setComment] = useState('');
  const [sending, setSending] = useState(false);
  const [error, setError] = useState('');

  const page = query.data?.worklogs;
  const worklogs = newestFirst(page?.worklogs ?? []);
  const total = page?.total ?? worklogs.length;
  const spentOk = isTimeSpent(timeSpent);
  const showInvalid = timeSpent.trim() !== '' && !spentOk;
  const canSend = spentOk && /^\d{4}-\d{2}-\d{2}$/.test(date) && !sending;

  const close = () => {
    setOpen(false);
    setTimeSpent('');
    setDate(today());
    setComment('');
    setError('');
  };

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (!canSend) return;
    setSending(true);
    setError('');
    const spent = timeSpent.trim().split(/\s+/).join(' ');
    try {
      await actions.logWork(issueKey, { timeSpent: spent, date, comment: comment.trim() });
      toast.success(t('worklogs.added', { key: issueKey, timeSpent: spent }));
      close();
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure));
    } finally {
      setSending(false);
    }
  };

  const tracking = [
    timetracking?.timeSpent && t('log.logged', { time: timetracking.timeSpent }),
    timetracking?.remainingEstimate && t('log.remaining', { time: timetracking.remainingEstimate }),
    timetracking?.originalEstimate && t('log.estimate', { time: timetracking.originalEstimate }),
  ].filter(Boolean);

  return (
    <section className="space-y-2" data-issue-worklogs="">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <h3 className="board-section__title">
          {t('log.title')}
          {total > 0 && <span className="board-column__count ms-1.5 font-normal">{total}</span>}
        </h3>
        {tracking.length > 0 && <span className="text-caption tabular-nums text-text-tertiary">{tracking.join(' · ')}</span>}
        <span className="flex-1" />
        {!open && (
          <button type="button" onClick={() => setOpen(true)} className={BTN_LINE} data-shape="pill">
            {t('log.logWork')}
          </button>
        )}
      </div>

      {open && (
        <form onSubmit={event => void submit(event)} className="board-note space-y-3 px-3 py-3" aria-label={t('log.formLabel', { key: issueKey })}>
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-[minmax(0,1fr)_auto]">
            <div className="space-y-1.5">
              <label htmlFor={`${id}-spent`} className="board-label block">{t('log.timeSpent')}</label>
              <input
                id={`${id}-spent`}
                value={timeSpent}
                onChange={event => setTimeSpent(event.target.value)}
                placeholder="1h 30m"
                className={FIELD}
                data-code=""
                dir="ltr"
                spellCheck={false}
                autoComplete="off"
                autoFocus
                aria-invalid={showInvalid}
                aria-describedby={`${id}-spent-hint`}
              />
              <p id={`${id}-spent-hint`} className={showInvalid ? 'text-caption text-state-error-fg' : 'board-hint'}>
                {showInvalid ? t('log.timeSpentInvalid') : t('log.timeSpentHint')}
              </p>
            </div>
            <div className="space-y-1.5">
              <label htmlFor={`${id}-date`} className="board-label block">{t('log.date')}</label>
              <input id={`${id}-date`} type="date" value={date} onChange={event => setDate(event.target.value)} className={FIELD} required />
            </div>
          </div>
          <div className="space-y-1.5">
            <label htmlFor={`${id}-comment`} className="board-label block">{t('log.comment')}</label>
            <GrowingTextarea
              id={`${id}-comment`}
              value={comment}
              onChange={event => setComment(event.target.value)}
              placeholder={t('log.commentPlaceholder')}
              minRows={2}
              maxHeight={240}
              className={FIELD}
            />
          </div>
          {error && <p role="alert" className="text-base text-state-error-fg">{error}</p>}
          <div className="flex items-center justify-end gap-2">
            <button type="button" onClick={close} disabled={sending} className={BTN_QUIET}>{t('cancel')}</button>
            <button type="submit" disabled={!canSend} className={BTN_PRIMARY}>
              {sending ? t('log.adding') : t('log.add')}
            </button>
          </div>
        </form>
      )}

      {query.isLoading && <LoadingStatus text={t('log.loading')} />}
      {query.error && <p role="alert" className="text-base text-state-error-fg">{String((query.error as Error).message ?? query.error)}</p>}
      {query.data && worklogs.length === 0 && <p className="text-base text-text-tertiary">{t('log.empty')}</p>}
      {worklogs.length > 0 && (
        <ul>
          {worklogs.map(log => {
            const author = log.author?.displayName ?? log.author?.name;
            return (
              <li key={log.id} data-worklog={log.id} className="board-comment flex gap-2.5 py-2.5 first:pt-1">
                <Avatar name={author ?? '?'} size={22} />
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-baseline gap-x-2 text-caption text-text-tertiary">
                    <span className="text-body font-medium text-text-primary">{author ?? '—'}</span>
                    <span className="text-body font-semibold tabular-nums text-text-primary">{log.timeSpent ?? '—'}</span>
                    <span className="tabular-nums">{day(log.started, i18n.language)}</span>
                  </div>
                  {log.comment && <p className="board-prose mt-1">{log.comment}</p>}
                </div>
              </li>
            );
          })}
        </ul>
      )}
      {worklogs.length > 0 && total > worklogs.length && (
        <p className="board-hint">{t('log.partial', { shown: worklogs.length, total })}</p>
      )}
    </section>
  );
}
