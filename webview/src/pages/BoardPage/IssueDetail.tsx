import { useEffect, useState, type ReactNode } from 'react';
import { ArrowTopRightOnSquareIcon, CodeBracketSquareIcon, FolderIcon, XMarkIcon } from '@heroicons/react/24/outline';
import { getAdapter } from '@/adapters';
import { Dialog } from '@/components/Dialog';
import { useTranslation } from '@/i18n';
import type { JiraIssue, JiraTransition } from '@/shared';
import { DetailSkeleton, LoadingStatus, PillsSkeleton } from './BoardSkeletons';
import { BTN_ICON, BTN_LINE, BTN_PRIMARY, BTN_QUIET } from './boardLook';
import { issueUrl, requiredFields } from './columns';
import { BranchGlyph, IssuePriority, IssueType } from './IssueMarks';
import { IssueWorklogs } from './IssueWorklogs';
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
      <dt className="text-caption text-text-tertiary">{label}</dt>
      <dd className="mt-1 flex min-h-[20px] min-w-0 items-center gap-1.5 text-body text-text-primary">{children}</dd>
    </div>
  );
}

function Person({ name }: { name: string | undefined }) {
  if (!name) return <>—</>;
  return <><Avatar name={name} size={18} /><span className="truncate">{name}</span></>;
}

/**
 * One issue in full, in the shape every dialog of the board has: a head that says what it is, a
 * body that scrolls (its fields, the work started from it, the moves it can make now, its
 * worklogs with a form to log work, its
 * description and comments as the plain text Jira keeps: wiki markup is shown as it was typed,
 * never rendered as HTML), and a foot where the actions are, the main one at its end.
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
    <Dialog label={t('detail.label', { key: issueKey })} onClose={onClose} className="flex h-[720px] !max-h-full w-[min(660px,100%)] flex-col">
      <div className="board-dialog flex-1">
        <div className="board-dialog__head">
          <div className="min-w-0 flex-1">
            <div className="flex flex-wrap items-center gap-2">
              <IssueType name={fields.issuetype?.name} size="lg" />
              <span className="board-card__key !text-label">{issueKey}</span>
              {fields.status?.name && (
                <span className="board-chip text-caption" data-tone={statusTone(fields.status.statusCategory?.key)}>{fields.status.name}</span>
              )}
            </div>
            <h2 className="board-dialog__title mt-2">{fields.summary ?? summary ?? issueKey}</h2>
          </div>
          <button type="button" onClick={open} className={BTN_QUIET}>
            <ArrowTopRightOnSquareIcon width={14} height={14} aria-hidden="true" />
            {t('detail.openInJira')}
          </button>
          <button type="button" onClick={onClose} aria-label={t('detail.close')} className={BTN_ICON}>
            <XMarkIcon width={16} height={16} />
          </button>
        </div>
        <div className="board-dialog__body space-y-6">
          {issue.isLoading && <><LoadingStatus text={t('detail.loading')} /><DetailSkeleton /></>}
          {issue.error && <p role="alert" className="board-note px-3 py-2 text-base" data-tone="blocked">{String((issue.error as Error).message ?? issue.error)}</p>}
          {data && (
            <dl className="grid grid-cols-2 gap-x-5 gap-y-4 sm:grid-cols-3">
              <Field label={t('detail.type')}><span className="truncate">{fields.issuetype?.name ?? '—'}</span></Field>
              <Field label={t('detail.priority')}>{fields.priority?.name ? <IssuePriority name={fields.priority.name} /> : '—'}</Field>
              <Field label={t('detail.updated')}><span className="truncate tabular-nums">{when(fields.updated, i18n.language) ?? '—'}</span></Field>
              <Field label={t('detail.assignee')}><Person name={fields.assignee?.displayName} /></Field>
              <Field label={t('detail.reporter')}><Person name={fields.reporter?.displayName} /></Field>
              {(fields.labels?.length ?? 0) > 0 && (
                <Field label={t('detail.labels')}>
                  <span className="flex min-w-0 flex-wrap gap-1">
                    {fields.labels!.map(label => <span key={label} className="board-branch text-caption"><span>{label}</span></span>)}
                  </span>
                </Field>
              )}
            </dl>
          )}
          {work && (
            <section className="space-y-2">
              <h3 className="board-section__title">{t('work.title')}</h3>
              <dl className="board-work px-3 py-2.5" data-issue-work="">
                <div>
                  <dt>
                    <FolderIcon width={14} height={14} className="shrink-0" aria-hidden="true" />
                    {t('work.folder')}
                  </dt>
                  <dd className="truncate font-mono" dir="ltr" title={work.workingDir}>{work.workingDir}</dd>
                </div>
                {work.branch && (
                  <div>
                    <dt>
                      <BranchGlyph className="shrink-0" size={14} />
                      {t('work.branch')}
                    </dt>
                    <dd className="truncate font-mono" dir="ltr" title={work.branch}>{work.branch}</dd>
                  </div>
                )}
                {work.pullRequest && (
                  <div>
                    <dt>
                      <CodeBracketSquareIcon width={14} height={14} className="shrink-0" aria-hidden="true" />
                      {t('work.pullRequestLabel')}
                    </dt>
                    <dd><span className="board-chip text-caption" data-tone="info">{t('work.pullRequest', { id: work.pullRequest.id })}</span></dd>
                  </div>
                )}
              </dl>
            </section>
          )}
          <section className="space-y-2">
            <h3 className="board-section__title">{t('detail.transitions')}</h3>
            {transitionsError && <p role="alert" className="text-base text-state-error-fg">{transitionsError}</p>}
            {transitions === null && !transitionsError && <><LoadingStatus text={t('move.loading')} /><PillsSkeleton /></>}
            {transitions !== null && transitions.length === 0 && <p className="text-base text-text-tertiary">{t('move.noTransitions', { key: issueKey })}</p>}
            {(transitions ?? []).length > 0 && (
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
                      className={BTN_LINE}
                      data-shape="pill"
                    >
                      {transition.name}
                      {transition.to?.name && transition.to.name !== transition.name && <span data-dim=""> → {transition.to.name}</span>}
                    </button>
                  );
                })}
              </div>
            )}
          </section>
          {data && <IssueWorklogs issueKey={issueKey} timetracking={fields.timetracking} />}
          {data && (
            <section className="space-y-2">
              <h3 className="board-section__title">{t('detail.description')}</h3>
              {fields.description
                ? <p className="board-prose">{fields.description}</p>
                : <p className="text-base text-text-tertiary">{t('detail.noDescription')}</p>}
            </section>
          )}
          {data && (
            <section className="space-y-2">
              <h3 className="board-section__title">
                {t('detail.comments')}
                {comments.length > 0 && <span className="board-column__count ms-1.5 font-normal">{comments.length}</span>}
              </h3>
              {comments.length === 0 && <p className="text-base text-text-tertiary">{t('detail.noComments')}</p>}
              {comments.length > 0 && (
                <ul>
                  {comments.map(comment => {
                    const author = comment.author?.displayName ?? comment.author?.name;
                    return (
                      <li key={comment.id} className="board-comment flex gap-2.5 py-3 first:pt-1">
                        <Avatar name={author ?? '?'} size={22} />
                        <div className="min-w-0 flex-1">
                          <div className="flex flex-wrap items-baseline gap-x-2 text-caption text-text-tertiary">
                            <span className="text-body font-medium text-text-primary">{author ?? '—'}</span>
                            <span className="tabular-nums">{when(comment.created, i18n.language)}</span>
                          </div>
                          <p className="board-prose mt-1">{comment.body ?? ''}</p>
                        </div>
                      </li>
                    );
                  })}
                </ul>
              )}
            </section>
          )}
        </div>
        <div className="board-dialog__foot">
          {work && (
            <button type="button" onClick={() => void workActions.forgetWork(issueKey)} title={t('work.forgetHint')} className={BTN_QUIET} data-size="lg">
              {t('work.forget')}
            </button>
          )}
          <span className="flex-1" />
          {work?.pullRequest?.url && (
            <button type="button" onClick={() => { void getAdapter().openUrl(work.pullRequest!.url!).catch(() => undefined); }} className={BTN_LINE} data-size="lg">
              {t('pr.openInBitbucket')}
            </button>
          )}
          {work && bitbucketReady && (
            <button type="button" onClick={() => onPullRequest(work.workingDir)} className={BTN_LINE} data-size="lg">
              {t('work.openPullRequest')}
            </button>
          )}
          <button type="button" onClick={onStart} disabled={!data} className={BTN_PRIMARY} data-size="lg">
            {work ? t('work.startAgain') : t('work.start')}
          </button>
        </div>
      </div>
    </Dialog>
  );
}
