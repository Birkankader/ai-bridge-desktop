import { useMemo, useState } from 'react';
import { useQueries } from '@tanstack/react-query';
import toast from 'react-hot-toast';
import { ArrowTopRightOnSquareIcon, XMarkIcon } from '@heroicons/react/24/outline';
import { getAdapter } from '@/adapters';
import { Dialog } from '@/components/Dialog';
import { Select, type SelectOption } from '@/components/Select';
import { useBridge } from '@/hooks/useBridge';
import { displayNameOf, useProjectsList, type Project } from '@/hooks/useProjectsList';
import { useTranslation } from '@/i18n';
import { MessageType, type BitbucketActivity, type BitbucketAnchor, type BitbucketComment, type BitbucketParticipant, type BitbucketRepositoryAnswer } from '@/shared';
import { DiffView, anchorLabel } from './DiffView';
import { pullRequestUrl } from './PullRequestDialog';
import { clearReview, removeDraft, setReview, updateDraft, useReview, type Draft } from './reviewDrafts';
import { messageOf, usePullRequest, useWorkActions, type PullRequestRef } from './useWork';

type Tab = 'changes' | 'activity' | 'review';
const QUIET = 'rounded border border-border-default px-2 py-1 text-xs text-text-primary hover:bg-surface-hover disabled:opacity-50';
const NO_FOLDER = '';

function when(value: number | undefined, language: string): string {
  return value ? new Date(value).toLocaleString(language) : '';
}

function statusTone(status: BitbucketParticipant['status']): string {
  if (status === 'APPROVED') return 'text-state-success-fg';
  if (status === 'NEEDS_WORK') return 'text-state-warning-fg';
  return 'text-text-tertiary';
}

/** One comment and its replies, as plain text. */
function CommentBlock({ comment, place, language }: { comment: BitbucketComment; place?: string | null; language: string }) {
  return (
    <div className="rounded border border-border-subtle p-2">
      <div className="flex flex-wrap gap-2 text-[11px] text-text-tertiary">
        <span className="font-medium text-text-secondary">{comment.author?.displayName ?? comment.author?.name ?? '—'}</span>
        <span>{when(comment.createdDate, language)}</span>
        {place && <span className="font-mono">{place}</span>}
      </div>
      <p className="mt-1 whitespace-pre-wrap break-words text-sm text-text-primary">{comment.text}</p>
      {(comment.comments ?? []).length > 0 && (
        <div className="ms-3 mt-2 space-y-2 border-s border-border-subtle ps-2">
          {comment.comments!.map(reply => <CommentBlock key={reply.id} comment={reply} language={language} />)}
        </div>
      )}
    </div>
  );
}

/** The project folders that are clones of the pull request's repository, by their git remotes. */
function useCloneOptions(ref: PullRequestRef, projects: Project[], names: (project: Project) => string): SelectOption[] {
  const { send, isConnected } = useBridge();
  const answers = useQueries({
    queries: projects.map(project => ({
      queryKey: [MessageType.GET_BITBUCKET_REPOSITORY, 'board', project.path],
      enabled: isConnected,
      retry: false,
      staleTime: 5 * 60_000,
      queryFn: () => send<BitbucketRepositoryAnswer>(MessageType.GET_BITBUCKET_REPOSITORY, { workingDir: project.path }),
    })),
  });
  return projects
    .filter((_, index) => {
      const repository = answers[index]?.data?.repository;
      return repository?.projectKey === ref.projectKey && repository?.slug === ref.slug;
    })
    .map(project => ({ value: project.path, label: `${names(project)} · ${project.path}` }));
}

/** Where the review runs: a clone of the repository (the agent reads the branch), or the diff alone. */
function ClonePicker({ pullRequest, projects, names, value, onChange }: {
  pullRequest: PullRequestRef; projects: Project[]; names: (project: Project) => string; value: string; onChange: (value: string) => void;
}) {
  const { t } = useTranslation('board');
  const clones = useCloneOptions(pullRequest, projects, names);
  const options: SelectOption[] = [{ value: NO_FOLDER, label: t('review.diffOnly'), italic: true }, ...clones];
  return (
    <Select
      value={options.some(option => option.value === value) ? value : NO_FOLDER}
      options={options}
      onChange={onChange}
      ariaLabel={t('review.folder')}
      className="min-w-[220px] rounded border border-border-default bg-surface-overlay px-2 py-1 text-xs text-text-primary"
    />
  );
}

function DraftRow({ draft, pullRequest }: { draft: Draft; pullRequest: PullRequestRef }) {
  const { t } = useTranslation('board');
  return (
    <li className={`rounded border p-2 ${draft.posted ? 'border-state-success-border opacity-70' : 'border-border-subtle'}`} data-draft={draft.id}>
      <div className="flex items-center gap-2 text-[11px] text-text-tertiary">
        <input
          type="checkbox"
          checked={draft.selected}
          disabled={draft.posted}
          onChange={event => updateDraft(pullRequest, draft.id, { selected: event.target.checked })}
          aria-label={t('review.select')}
        />
        {draft.severity && <span className="rounded bg-surface-sunken px-1.5 py-0.5 uppercase">{draft.severity}</span>}
        <span className="min-w-0 flex-1 truncate font-mono">{anchorLabel(draft.anchor) ?? t('review.general')}</span>
        {draft.posted
          ? <span className="text-state-success-fg">{t('review.posted')}</span>
          : <button type="button" onClick={() => removeDraft(pullRequest, draft.id)} className="hover:text-text-primary">{t('review.discard')}</button>}
      </div>
      <textarea
        value={draft.text}
        disabled={draft.posted}
        onChange={event => updateDraft(pullRequest, draft.id, { text: event.target.value })}
        rows={Math.min(6, Math.max(2, draft.text.split('\n').length))}
        aria-label={t('review.draftText')}
        className="mt-1 w-full rounded border border-border-default bg-surface-overlay px-2 py-1 text-sm text-text-primary disabled:opacity-70"
      />
      {draft.error && <p role="alert" className="text-xs text-state-error-fg">{draft.error}</p>}
    </li>
  );
}

/**
 * One pull request: its changes with a comment box on any line, its activity, the verdict
 * (approve, needs work), and a review whose comments are drafts in the app until the user posts
 * the ones they choose.
 */
export function PullRequestView({ pullRequest, onClose }: { pullRequest: PullRequestRef; onClose: () => void }) {
  const { t, i18n } = useTranslation('board');
  const actions = useWorkActions();
  const query = usePullRequest(pullRequest);
  const review = useReview(pullRequest);
  const { projects, projectMeta } = useProjectsList();
  const [tab, setTab] = useState<Tab>('changes');
  const [folder, setFolder] = useState(NO_FOLDER);
  const [reviewing, setReviewing] = useState(false);
  const [posting, setPosting] = useState(false);
  const [busy, setBusy] = useState(false);
  const [general, setGeneral] = useState('');
  const [error, setError] = useState('');
  const data = query.data;
  const url = data ? pullRequestUrl(data.pullRequest) : null;

  const comments = useMemo(() => (data?.activities?.values ?? []).filter((activity): activity is BitbucketActivity & { comment: BitbucketComment } => (
    activity.action === 'COMMENTED' && Boolean(activity.comment))), [data]);
  const chosen = (review?.drafts ?? []).filter(draft => draft.selected && !draft.posted && draft.text.trim());

  const act = async (work: () => Promise<void>) => {
    setBusy(true);
    setError('');
    try { await work(); } catch (caught) { setError(messageOf(caught)); } finally { setBusy(false); }
  };
  const startReview = async () => {
    setReviewing(true);
    setError('');
    try {
      setReview(pullRequest, await actions.review(pullRequest, folder || null));
    } catch (caught) {
      setError(messageOf(caught));
    } finally {
      setReviewing(false);
    }
  };
  // One at a time, in order: a draft Bitbucket refuses keeps its error and stays a draft.
  const postChosen = async () => {
    setPosting(true);
    let posted = 0;
    for (const draft of chosen) {
      try {
        await actions.comment(pullRequest, draft.text.trim(), draft.anchor as BitbucketAnchor | undefined);
        updateDraft(pullRequest, draft.id, { posted: true, selected: false, error: undefined });
        posted += 1;
      } catch (caught) {
        updateDraft(pullRequest, draft.id, { error: messageOf(caught) });
      }
    }
    setPosting(false);
    if (posted > 0) toast.success(t('review.postedCount', { posted }));
  };

  const tabs: Array<{ id: Tab; label: string }> = [
    { id: 'changes', label: t('review.changes') },
    { id: 'activity', label: `${t('review.activity')}${comments.length ? ` (${comments.length})` : ''}` },
    { id: 'review', label: `${t('review.drafts')}${review ? ` (${review.drafts.filter(draft => !draft.posted).length})` : ''}` },
  ];

  return (
    <Dialog label={t('review.label', { id: pullRequest.id })} onClose={onClose} className="flex h-[calc(100dvh-2rem)] w-[min(1000px,100%)] flex-col">
      <div className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-lg border border-border-default bg-surface-raised shadow-xl">
        <div className="flex items-start gap-2 border-b border-border-subtle px-4 py-3">
          <div className="min-w-0 flex-1">
            <div className="font-mono text-xs text-text-tertiary">{pullRequest.projectKey}/{pullRequest.slug} #{pullRequest.id}{data ? ` · ${data.pullRequest.state}` : ''}</div>
            <h2 className="mt-0.5 break-words text-base font-semibold text-text-primary">{data?.pullRequest.title ?? t('review.loading')}</h2>
            {data && (
              <div className="mt-1 flex flex-wrap gap-x-3 text-xs text-text-secondary">
                <span className="font-mono">{data.pullRequest.fromRef.displayId} → {data.pullRequest.toRef.displayId}</span>
                <span>{data.pullRequest.author?.user.displayName ?? data.pullRequest.author?.user.name}</span>
                {(data.pullRequest.reviewers ?? []).map(reviewer => (
                  <span key={reviewer.user.name} className={statusTone(reviewer.status)}>
                    {reviewer.user.displayName ?? reviewer.user.name}: {t(`review.status.${reviewer.status ?? 'UNAPPROVED'}`)}
                  </span>
                ))}
              </div>
            )}
          </div>
          {url && (
            <button type="button" onClick={() => { void getAdapter().openUrl(url).catch(() => undefined); }} className="flex shrink-0 items-center gap-1 rounded px-2 py-1 text-xs text-text-secondary hover:bg-surface-hover hover:text-text-primary">
              <ArrowTopRightOnSquareIcon width={14} height={14} />
              {t('pr.openInBitbucket')}
            </button>
          )}
          <button type="button" onClick={onClose} aria-label={t('detail.close')} className="shrink-0 rounded p-1 text-text-secondary hover:bg-surface-hover hover:text-text-primary">
            <XMarkIcon width={16} height={16} />
          </button>
        </div>
        <div className="flex flex-wrap items-center gap-2 border-b border-border-subtle px-4 py-2">
          <div role="tablist" aria-label={t('review.tabs')} className="flex flex-1 gap-1">
            {tabs.map(each => (
              <button key={each.id} type="button" role="tab" aria-selected={tab === each.id} onClick={() => setTab(each.id)} className={`rounded-md px-2.5 py-1 text-sm ${tab === each.id ? 'bg-surface-pressed font-semibold text-text-primary' : 'text-text-secondary hover:bg-surface-hover'}`}>
                {each.label}
              </button>
            ))}
          </div>
          <button type="button" className={QUIET} disabled={busy || !data} onClick={() => void act(() => actions.setStatus(pullRequest, 'APPROVED'))}>{t('review.approve')}</button>
          <button type="button" className={QUIET} disabled={busy || !data} onClick={() => void act(() => actions.setStatus(pullRequest, 'NEEDS_WORK'))}>{t('review.needsWork')}</button>
          <button type="button" className={QUIET} disabled={busy || !data} onClick={() => void act(() => actions.setStatus(pullRequest, 'UNAPPROVED'))}>{t('review.clearVerdict')}</button>
        </div>
        <div className="min-h-0 flex-1 space-y-3 overflow-y-auto px-4 py-3">
          {query.isLoading && <p className="text-sm text-text-secondary">{t('review.loading')}</p>}
          {(query.error || error) && <p role="alert" className="whitespace-pre-wrap text-sm text-state-error-fg">{error || messageOf(query.error)}</p>}
          {data && tab === 'changes' && (
            <DiffView diff={data.diff} onComment={(anchor, text) => actions.comment(pullRequest, text, anchor)} />
          )}
          {data && tab === 'activity' && (
            <>
              {data.pullRequest.description && (
                <p className="whitespace-pre-wrap break-words rounded border border-border-subtle p-2 text-sm text-text-primary">{data.pullRequest.description}</p>
              )}
              {comments.length === 0 && <p className="text-sm text-text-tertiary">{t('detail.noComments')}</p>}
              {comments.map(activity => (
                <CommentBlock
                  key={activity.id}
                  comment={activity.comment}
                  language={i18n.language}
                  place={activity.commentAnchor?.path ? anchorLabel({ path: activity.commentAnchor.path, line: activity.commentAnchor.line }) : null}
                />
              ))}
              <div className="space-y-1">
                <textarea value={general} onChange={event => setGeneral(event.target.value)} rows={3} aria-label={t('review.commentBox')} placeholder={t('review.generalPlaceholder')} className="w-full rounded border border-border-default bg-surface-overlay px-2 py-1 text-sm text-text-primary" />
                <div className="flex justify-end">
                  <button type="button" disabled={busy || !general.trim()} onClick={() => void act(async () => { await actions.comment(pullRequest, general.trim()); setGeneral(''); })} className="rounded bg-accent-primary px-2 py-1 text-xs text-accent-primary-fg hover:bg-accent-primary-hover disabled:opacity-50">{t('review.post')}</button>
                </div>
              </div>
            </>
          )}
          {data && tab === 'review' && (
            <>
              <p className="text-xs text-text-secondary">{t('review.hint')}</p>
              <div className="flex flex-wrap items-center gap-2">
                <span className="text-xs font-medium text-text-secondary">{t('review.folder')}</span>
                <ClonePicker pullRequest={pullRequest} projects={projects} names={project => displayNameOf(project, projectMeta)} value={folder} onChange={setFolder} />
                <button type="button" onClick={() => void startReview()} disabled={reviewing} className="rounded bg-accent-primary px-3 py-1 text-xs text-accent-primary-fg hover:bg-accent-primary-hover disabled:opacity-50">
                  {reviewing ? t('review.reviewing') : review ? t('review.again') : t('review.start')}
                </button>
                {review && <button type="button" className={QUIET} onClick={() => clearReview(pullRequest)}>{t('review.clear')}</button>}
              </div>
              {reviewing && <p className="text-xs text-text-tertiary">{folder ? t('review.agentWorking') : t('review.modelWorking')}</p>}
              {review && (
                <>
                  <p className="text-[11px] text-text-tertiary">{t(`review.source.${review.source}`)}</p>
                  {review.summary && <p className="whitespace-pre-wrap rounded border border-border-subtle p-2 text-sm text-text-primary">{review.summary}</p>}
                  {review.drafts.length === 0 && <p className="text-sm text-text-tertiary">{t('review.noDrafts')}</p>}
                  <ul className="space-y-2">
                    {review.drafts.map(draft => <DraftRow key={draft.id} draft={draft} pullRequest={pullRequest} />)}
                  </ul>
                  {review.drafts.some(draft => !draft.posted) && (
                    <div className="flex justify-end">
                      <button type="button" onClick={() => void postChosen()} disabled={posting || chosen.length === 0} className="rounded bg-accent-primary px-3 py-1.5 text-sm text-accent-primary-fg hover:bg-accent-primary-hover disabled:opacity-50">
                        {posting ? t('review.posting') : t('review.postChosen', { chosen: chosen.length })}
                      </button>
                    </div>
                  )}
                </>
              )}
            </>
          )}
        </div>
      </div>
    </Dialog>
  );
}
