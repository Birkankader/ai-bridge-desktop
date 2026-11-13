import { useEffect, useState, type ReactNode } from 'react';
import { ArrowTopRightOnSquareIcon, XMarkIcon } from '@heroicons/react/24/outline';
import { getAdapter } from '@/adapters';
import { Dialog } from '@/components/Dialog';
import { useTranslation } from '@/i18n';
import type { JiraIssue, JiraTransition } from '@/shared';
import { issueUrl, requiredFields } from './columns';
import { IssuePriority, IssueType } from './IssueMarks';
import { Avatar } from './ReviewMarks';
import { useBoardActions, useIssue } from './useBoard';
import { useWorkActions } from './useWork';

function when(value: unknown, language: string): string | null {
  if (typeof value !== 'string') return null;
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? value : date.toLocaleString(language);
}

/** A status chip's colour, by the status category every Jira status has. */
function statusTone(category: string | undefined): string {
  return category === 'done' ? 'ready' : category === 'indeterminate' ? 'info' : 'pending';
}

function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="min-w-0">
      <dt className="text-[11px] text-text-tertiary">{label}</dt>
      <dd className="mt-0.5 flex min-h-[20px] items-center gap-1.5 truncate text-sm text-text-primary">{children}</dd>
    </div>
  );
}

/**
 * One issue in full: its fields, its description and comments as the plain text Jira keeps (wiki
 * markup is shown as it was typed, never rendered as HTML), the transitions it can make now, and a
 * link to its page on the server.
 */
export function IssueDetail({ issueKey, summary, jiraUrl, busy, onClose, onTransition, bitbucketReady, onStart, onPullRequest }: {
  issueKey: string;
  /** The summary the board already has, shown while the issue loads. */
  summary?: string;
  jiraUrl: string;
  busy: boolean;
  onClose: () => void;
  onTransition: (transition: JiraTransition) => void;
  bitbucketReady: boolean;
  /** Start a chat from this issue. */
  onStart: () => void;
  /** Open a pull request from the folder the issue's work is in. */
  onPullRequest: (workingDir: string) => void;
}) {
  const { t, i18n } = useTranslation('board');
  const actions = useBoardActions();
  const workActions = useWorkActions();
  const issue = useIssue(issueKey);
  const work = issue.data?.work ?? null;
  const [transitions, setTransitions] = useState<JiraTransition[] | null>(null);
  const [transitionsError, setTransitionsError] = useState('');
  const status = issue.data?.issue.fields?.status?.id;
  useEffect(() => {
    let live = true;
    setTransitions(null);
    setTransitionsError('');
    actions.transitions(issueKey).then(
      list => { if (live) setTransitions(list); },
      error => { if (live) setTransitionsError(error instanceof Error ? error.message : String(error)); },
    );
    return () => { live = false; };
    // Asked again after a move: the status changes what the issue can do next.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [issueKey, status]);

  const data: JiraIssue | undefined = issue.data?.issue;
  const fields = data?.fields ?? {};
  const comments = fields.comment?.comments ?? [];
  const open = () => { void getAdapter().openUrl(issueUrl(jiraUrl, issueKey)).catch(() => undefined); };

  return (
    <Dialog label={t('detail.label', { key: issueKey })} onClose={onClose} className="flex h-[calc(100dvh-2rem)] w-[min(640px,100%)] flex-col">
      <div className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-2xl border border-border-default bg-surface-raised shadow-xl">
        <div className="flex items-start gap-2 border-b border-border-subtle px-5 pb-3 pt-4">
          <div className="min-w-0 flex-1">
            <div className="flex items-center gap-1.5 font-mono text-xs text-text-tertiary">
              <IssueType name={fields.issuetype?.name} />
              {issueKey}
              {fields.status?.name && (
                <span className="board-chip ms-1 font-sans text-[11px]" data-tone={statusTone(fields.status.statusCategory?.key)}>{fields.status.name}</span>
              )}
            </div>
            <h2 className="mt-1 break-words text-[1.2308rem] font-semibold leading-snug tracking-[-0.012em] text-text-primary">{fields.summary ?? summary ?? issueKey}</h2>
          </div>
          <button type="button" onClick={open} className="flex shrink-0 items-center gap-1 rounded-md px-2 py-1 text-xs text-text-secondary hover:bg-surface-hover hover:text-text-primary">
            <ArrowTopRightOnSquareIcon width={14} height={14} />
            {t('detail.openInJira')}
          </button>
          <button type="button" onClick={onClose} aria-label={t('detail.close')} className="shrink-0 rounded-md p-1 text-text-secondary hover:bg-surface-hover hover:text-text-primary">
            <XMarkIcon width={16} height={16} />
          </button>
        </div>
        <div className="min-h-0 flex-1 space-y-5 overflow-y-auto overscroll-contain px-5 py-4">
          {issue.isLoading && <p className="text-sm text-text-secondary">{t('detail.loading')}</p>}
          {issue.error && <p role="alert" className="text-sm text-state-error-fg">{String((issue.error as Error).message ?? issue.error)}</p>}
          {data && (
            <dl className="grid grid-cols-2 gap-x-4 gap-y-3 rounded-xl bg-surface-sunken/60 p-3 sm:grid-cols-3">
              <Field label={t('detail.status')}>{fields.status?.name ?? '—'}</Field>
              <Field label={t('detail.type')}>{fields.issuetype?.name ?? '—'}</Field>
              <Field label={t('detail.priority')}>{fields.priority?.name ? <IssuePriority name={fields.priority.name} /> : '—'}</Field>
              <Field label={t('detail.assignee')}>{fields.assignee?.displayName ? <><Avatar name={fields.assignee.displayName} size={18} />{fields.assignee.displayName}</> : '—'}</Field>
              <Field label={t('detail.reporter')}>{fields.reporter?.displayName ? <><Avatar name={fields.reporter.displayName} size={18} />{fields.reporter.displayName}</> : '—'}</Field>
              <Field label={t('detail.updated')}>{when(fields.updated, i18n.language) ?? '—'}</Field>
              {(fields.labels?.length ?? 0) > 0 && <Field label={t('detail.labels')}>{fields.labels!.join(', ')}</Field>}
            </dl>
          )}
          <section className="space-y-1.5">
            <h3 className="text-xs font-semibold text-text-secondary">{t('work.title')}</h3>
            {work && (
              <p className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-text-secondary">
                <span className="break-all">{work.workingDir}</span>
                {work.branch && <span className="board-branch text-[11px]"><span>{work.branch}</span></span>}
                {work.pullRequest && <span className="board-chip text-[11px]" data-tone="pending">{t('work.pullRequest', { id: work.pullRequest.id })}</span>}
              </p>
            )}
            <div className="flex flex-wrap gap-1.5">
              <button type="button" onClick={onStart} disabled={!data} className="rounded-md bg-accent-primary px-2.5 py-1 text-xs text-accent-primary-fg hover:bg-accent-primary-hover disabled:opacity-50">
                {work ? t('work.startAgain') : t('work.start')}
              </button>
              {work && bitbucketReady && (
                <button type="button" onClick={() => onPullRequest(work.workingDir)} className="rounded border border-border-default px-2 py-1 text-xs text-text-primary hover:bg-surface-hover">
                  {t('work.openPullRequest')}
                </button>
              )}
              {work?.pullRequest?.url && (
                <button type="button" onClick={() => { void getAdapter().openUrl(work.pullRequest!.url!).catch(() => undefined); }} className="rounded border border-border-default px-2 py-1 text-xs text-text-primary hover:bg-surface-hover">
                  {t('pr.openInBitbucket')}
                </button>
              )}
              {work && (
                <button type="button" onClick={() => void workActions.forgetWork(issueKey)} title={t('work.forgetHint')} className="rounded px-2 py-1 text-xs text-text-secondary hover:bg-surface-hover">
                  {t('work.forget')}
                </button>
              )}
            </div>
          </section>
          <section>
            <h3 className="mb-1 text-xs font-semibold text-text-secondary">{t('detail.transitions')}</h3>
            {transitionsError && <p role="alert" className="text-sm text-state-error-fg">{transitionsError}</p>}
            {transitions === null && !transitionsError && <p className="text-sm text-text-tertiary">{t('move.loading')}</p>}
            {transitions !== null && transitions.length === 0 && <p className="text-sm text-text-tertiary">{t('move.noTransitions', { key: issueKey })}</p>}
            <div className="flex flex-wrap gap-1.5">
              {(transitions ?? []).map(transition => {
                const needs = requiredFields(transition);
                return (
                  <button
                    key={transition.id}
                    type="button"
                    disabled={busy}
                    onClick={() => onTransition(transition)}
                    title={needs.length > 0 ? t('move.needsFields', { fields: needs.join(', ') }) : transition.to?.name}
                    className="rounded-full border border-border-default px-2.5 py-1 text-xs text-text-primary hover:border-border-strong hover:bg-surface-hover disabled:opacity-50"
                  >
                    {transition.name}
                    {transition.to?.name && transition.to.name !== transition.name && <span className="text-text-tertiary"> → {transition.to.name}</span>}
                  </button>
                );
              })}
            </div>
          </section>
          {data && (
            <section>
              <h3 className="mb-1 text-xs font-semibold text-text-secondary">{t('detail.description')}</h3>
              {fields.description
                ? <p className="whitespace-pre-wrap break-words text-sm text-text-primary">{fields.description}</p>
                : <p className="text-sm text-text-tertiary">{t('detail.noDescription')}</p>}
            </section>
          )}
          {data && (
            <section>
              <h3 className="mb-1 text-xs font-semibold text-text-secondary">{t('detail.comments')}</h3>
              {comments.length === 0 && <p className="text-sm text-text-tertiary">{t('detail.noComments')}</p>}
              <ul className="space-y-3">
                {comments.map(comment => (
                  <li key={comment.id} className="rounded-xl border border-border-subtle p-2.5">
                    <div className="flex items-center gap-2 text-[11px] text-text-tertiary">
                      <Avatar name={comment.author?.displayName ?? comment.author?.name ?? '?'} size={18} />
                      <span className="font-medium text-text-secondary">{comment.author?.displayName ?? comment.author?.name ?? '—'}</span>
                      <span>{when(comment.created, i18n.language)}</span>
                    </div>
                    <p className="mt-1 whitespace-pre-wrap break-words text-sm text-text-primary">{comment.body ?? ''}</p>
                  </li>
                ))}
              </ul>
            </section>
          )}
        </div>
      </div>
    </Dialog>
  );
}
