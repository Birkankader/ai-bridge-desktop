import { useEffect, useMemo, useState } from 'react';
import toast from 'react-hot-toast';
import { ArrowTopRightOnSquareIcon, ArrowsPointingInIcon, CheckIcon, DocumentArrowDownIcon, ExclamationTriangleIcon, WrenchScrewdriverIcon, XMarkIcon } from '@heroicons/react/24/outline';
import { getAdapter } from '@/adapters';
import { DIALOG_REQUEST_TIMEOUT_MS } from '@/api/bridge/Bridge';
import { useConfirmDialog } from '@/components/ConfirmDialog/useConfirmDialog';
import { Dialog } from '@/components/Dialog';
import { Select, type SelectOption } from '@/components/Select';
import { isRemotePage } from '@/config/environment';
import { useBridge } from '@/hooks/useBridge';
import { displayNameOf, useProjectsList, type Project } from '@/hooks/useProjectsList';
import { useTranslation } from '@/i18n';
import { MessageType, type BitbucketActivity, type BitbucketAnchor, type BitbucketComment, type BitbucketParticipant, type BitbucketRepositoryAnswer, type BitbucketReviewView } from '@/shared';
import { useCloneOptions } from './cloneOptions';
import { exportEntries } from './commentExport';
import { buildEntries, fixDefaults } from './commentFix';
import { DiffView, anchorLabel } from './DiffView';
import { ExportCommentsDialog } from './ExportCommentsDialog';
import { FixCommentsDialog } from './FixCommentsDialog';
import { GrowingTextarea } from './GrowingTextarea';
import { MergeReadiness } from './MergeReadiness';
import { pullRequestUrl } from './PullRequestDialog';
import { reviewKey } from './readiness';
import { AgentPresence, Avatar, BranchPair, ScoreRing, useSourceWords } from './ReviewMarks';
import { ReviewProgress, usualDurations, useReviewedWords } from './ReviewProgress';
import { clearReview, removeDraft, seedReview, setReview, updateDraft, useReview, type Draft } from './reviewDrafts';
import { rememberedFolders, rememberFolder } from './reviewFolders';
import { useReviews } from './useReviews';
import { DIFF_ONLY, messageOf, usePullRequest, useWorkActions, type PullRequestRef } from './useWork';
import { Button } from '@/components/Button';
import { Tabs } from '@/components/Tabs';

type Tab = 'changes' | 'activity' | 'review';
const QUIET = 'board-verdict inline-flex items-center gap-1 rounded-md border border-border-default px-2 py-1 text-xs text-text-primary hover:bg-surface-hover disabled:opacity-50';
/** The picker's first entry and its default: the agent reads the branch in the app's own copy of the repository. */
const APP_COPY = '';
/** The picker's last entry: not a folder, it opens the folder dialog. */
const CHOOSE_FOLDER = '\u0000choose';

function when(value: number | undefined, language: string): string {
  return value ? new Date(value).toLocaleString(language) : '';
}

function statusTone(status: BitbucketParticipant['status']): string {
  if (status === 'APPROVED') return 'text-state-success-fg';
  if (status === 'NEEDS_WORK') return 'text-state-warning-fg';
  return 'text-text-tertiary';
}

function nameOf(user: { displayName?: string; name: string } | undefined): string {
  return user?.displayName ?? user?.name ?? '—';
}

/** One comment and its replies, as plain text. */
function CommentBlock({ comment, place, language }: { comment: BitbucketComment; place?: string | null; language: string }) {
  return (
    <div className="rounded-xl border border-border-subtle p-2.5">
      <div className="flex flex-wrap items-center gap-2 text-caption text-text-tertiary">
        <Avatar name={nameOf(comment.author)} size={18} />
        <span className="font-medium text-text-secondary">{nameOf(comment.author)}</span>
        <span>{when(comment.createdDate, language)}</span>
        {place && <span className="font-mono">{place}</span>}
      </div>
      <p className="mt-1.5 whitespace-pre-wrap break-words text-sm text-text-primary">{comment.text}</p>
      {(comment.comments ?? []).length > 0 && (
        <div className="ms-3 mt-2 space-y-2 border-s border-border-subtle ps-2">
          {comment.comments!.map(reply => <CommentBlock key={reply.id} comment={reply} language={language} />)}
        </div>
      )}
    </div>
  );
}

/**
 * Where the review runs: the agent reads the branch in the app's own copy of the repository (the
 * default, as automatic reviews do), or in a clone of the user's (the project folders that are
 * clones, and the folders chosen by hand before), or the model reads the diff alone. A last entry
 * opens the system's folder dialog.
 */
function ClonePicker({ pullRequest, projects, names, picked, value, onChange, onChoose }: {
  pullRequest: PullRequestRef; projects: Project[]; names: (project: Project) => string; picked: string[];
  value: string; onChange: (value: string) => void; onChoose: () => void;
}) {
  const { t } = useTranslation('board');
  const clones = useCloneOptions(pullRequest, projects, names);
  const chosen = picked
    .filter(path => !clones.some(option => option.value === path))
    .map(path => ({ value: path, label: path }));
  const options: SelectOption[] = [
    { value: APP_COPY, label: t('review.appCopy'), italic: true },
    ...clones,
    ...chosen,
    { value: DIFF_ONLY, label: t('review.diffOnly'), italic: true },
    { value: CHOOSE_FOLDER, label: t('review.chooseFolder'), italic: true },
  ];
  return (
    <Select
      value={options.some(option => option.value === value) ? value : APP_COPY}
      options={options}
      onChange={next => (next === CHOOSE_FOLDER ? onChoose() : onChange(next))}
      ariaLabel={t('review.folder')}
      className="min-w-[220px]"
    />
  );
}

function DraftRow({ draft, pullRequest, onDiscard }: { draft: Draft; pullRequest: PullRequestRef; onDiscard: (draft: Draft) => void }) {
  const { t } = useTranslation('board');
  return (
    <li className="board-draft py-2.5 pe-2.5 ps-3.5" data-draft={draft.id} data-severity={draft.severity} data-posted={draft.posted ? '' : undefined}>
      <div className="flex items-center gap-2 text-caption text-text-tertiary">
        <input
          type="checkbox"
          checked={draft.selected}
          disabled={draft.posted}
          onChange={event => updateDraft(pullRequest, draft.id, { selected: event.target.checked })}
          aria-label={t('review.select')}
        />
        {draft.severity && <span className="board-chip text-caption">{t(`review.severity.${draft.severity}`, { defaultValue: draft.severity })}</span>}
        <span className="min-w-0 flex-1 truncate font-mono">{anchorLabel(draft.anchor) ?? t('review.general')}</span>
        {draft.posted
          ? <span className="text-state-success-fg">{t('review.posted')}</span>
          : <button type="button" onClick={() => onDiscard(draft)} className="rounded px-1 hover:text-text-primary">{t('review.discard')}</button>}
      </div>
      <GrowingTextarea
        value={draft.text}
        disabled={draft.posted}
        onChange={event => updateDraft(pullRequest, draft.id, { text: event.target.value })}
        minRows={2}
        aria-label={t('review.draftText')}
        className="mt-1.5 w-full rounded-lg border border-border-control bg-surface-overlay px-2 py-1.5 text-sm text-text-primary disabled:opacity-70"
      />
      {draft.error && <p role="alert" className="text-xs text-state-error-fg">{draft.error}</p>}
    </li>
  );
}

/**
 * One pull request: whether it can be merged (Bitbucket's own answer and the agent's score, side
 * by side), its changes with a comment box on any line, its activity, the verdict (approve, needs
 * work), and a review whose comments are drafts in the app until the user posts the ones they
 * choose.
 */
export function PullRequestView({ pullRequest, onClose }: { pullRequest: PullRequestRef; onClose: () => void }) {
  const { t, i18n } = useTranslation('board');
  const actions = useWorkActions();
  const reviewedWords = useReviewedWords();
  const sourceWords = useSourceWords();
  const query = usePullRequest(pullRequest);
  const review = useReview(pullRequest);
  const { projects, projectMeta } = useProjectsList();
  const [tab, setTab] = useState<Tab>('changes');
  const { send } = useBridge();
  const [folder, setFolder] = useState(APP_COPY);
  const [picked, setPicked] = useState(() => rememberedFolders(pullRequest));
  const [asked, setAsked] = useState(false);
  const [posting, setPosting] = useState(false);
  const [busy, setBusy] = useState(false);
  const [general, setGeneral] = useState('');
  const [error, setError] = useState('');
  const [merging, setMerging] = useState(false);
  const [exporting, setExporting] = useState(false);
  // Fixing in a chat: the comments and builds, or the failed builds only (from the builds gate).
  const [fixing, setFixing] = useState<false | 'all' | 'builds'>(false);
  const { confirm, confirmDialog } = useConfirmDialog();
  const data = query.data;
  const url = data ? pullRequestUrl(data.pullRequest) : null;
  // Where the review stands now: the list every window keeps current, or what this answer carried.
  const reviews = useReviews(true);
  const live = reviews.data?.reviews?.[reviewKey(pullRequest)] ?? data?.review ?? null;
  // What a review usually takes, from the saved ones the list knows.
  const usual = useMemo(() => usualDurations(reviews.data?.reviews), [reviews.data?.reviews]);
  const reviewing = asked || live?.state === 'reviewing';
  // The review as it runs or waits; between the click and the core's first word, one made up from the choice.
  const running: BitbucketReviewView | null = live?.state === 'reviewing' || live?.state === 'queued'
    ? live
    : asked
      ? { key: reviewKey(pullRequest), state: 'reviewing', review: null, source: folder === DIFF_ONLY ? 'model' : 'agent', agent: live?.agent ?? live?.review?.agent ?? null }
      : null;
  // The saved review's drafts come into the window once; a newer review brings its own.
  const saved = live?.review ?? null;
  useEffect(() => { seedReview(pullRequest, saved); }, [pullRequest, saved]);

  const comments = useMemo(() => (data?.activities?.values ?? []).filter((activity): activity is BitbucketActivity & { comment: BitbucketComment } => (
    activity.action === 'COMMENTED' && Boolean(activity.comment))), [data]);
  const chosen = (review?.drafts ?? []).filter(draft => draft.selected && !draft.posted && draft.text.trim());
  // What the PDF export offers: every comment and reply, then the drafts as this window holds them.
  const reviewer = review?.agent ? t('export.reviewerAgent', { agent: review.agent }) : t('export.reviewer');
  const entries = useMemo(
    () => exportEntries(data?.activities?.values ?? [], review, reviewer),
    [data, review, reviewer],
  );
  // The fix in a chat also offers each failed build of the branch's latest commit, first.
  const fixEntries = useMemo(() => [...buildEntries(data?.builds?.values), ...entries], [data, entries]);
  // What the fix dialog ticks at first, so the button and its Start chat say the same number.
  const fixCount = useMemo(() => fixDefaults(fixEntries).size, [fixEntries]);

  const act = async (work: () => Promise<void>) => {
    setBusy(true);
    setError('');
    try { await work(); } catch (caught) { setError(messageOf(caught)); } finally { setBusy(false); }
  };
  // A folder outside the project list: it is taken only when it is a clone of this repository, so
  // the review does not fail on it later.
  const chooseFolder = async () => {
    setError('');
    try {
      const answer = await send<{ path?: string | null }>(MessageType.OPEN_FOLDER_DIALOG, {}, { timeout: DIALOG_REQUEST_TIMEOUT_MS });
      const path = answer?.path;
      if (!path) return;
      const found = await send<BitbucketRepositoryAnswer>(MessageType.GET_BITBUCKET_REPOSITORY, { workingDir: path });
      if (found?.repository?.projectKey !== pullRequest.projectKey || found.repository.slug !== pullRequest.slug) {
        setError(t('review.notAClone', { path, repository: `${pullRequest.projectKey}/${pullRequest.slug}` }));
        return;
      }
      setPicked(rememberFolder(pullRequest, path));
      setFolder(path);
    } catch (caught) {
      setError(messageOf(caught));
    }
  };
  const startReview = async () => {
    setAsked(true);
    setError('');
    try {
      setReview(pullRequest, await actions.review(pullRequest, folder || null));
    } catch (caught) {
      setError(messageOf(caught));
    } finally {
      setAsked(false);
    }
  };
  // One at a time, in order: a draft Bitbucket refuses keeps its error and stays a draft.
  const postChosen = async () => {
    setPosting(true);
    let posted = 0;
    for (const draft of chosen) {
      try {
        await actions.comment(pullRequest, draft.text.trim(), draft.anchor as BitbucketAnchor | undefined, draft.draftId);
        updateDraft(pullRequest, draft.id, { posted: true, selected: false, error: undefined });
        posted += 1;
      } catch (caught) {
        updateDraft(pullRequest, draft.id, { error: messageOf(caught) });
      }
    }
    setPosting(false);
    if (posted > 0) toast.success(t('review.postedCount', { posted }));
  };
  // Bitbucket's merge check decides; the button only says up front what it already answered.
  const open = data?.pullRequest.state === 'OPEN';
  const version = data?.pullRequest.version;
  const vetoed = data?.merge?.conflicted === true || data?.merge?.canMerge === false;
  const mergeHint = data?.merge?.conflicted
    ? t('merge.conflicted')
    : (data?.merge?.vetoes ?? []).map(veto => veto.summaryMessage).filter(Boolean).join('\n') || (vetoed ? t('merge.vetoed') : '');
  const mergeNow = async () => {
    if (!data || typeof version !== 'number') return;
    const confirmed = await confirm({
      title: t('merge.confirmTitle', { id: pullRequest.id }),
      message: t('merge.confirmMessage', { from: data.pullRequest.fromRef.displayId, to: data.pullRequest.toRef.displayId }),
      confirmLabel: t('merge.merge'),
    });
    if (!confirmed) return;
    setMerging(true);
    setError('');
    try {
      await actions.merge(pullRequest, version);
      toast.success(t('merge.merged', { id: pullRequest.id, to: data.pullRequest.toRef.displayId }));
    } catch (caught) {
      setError(messageOf(caught));
    } finally {
      setMerging(false);
    }
  };
  const discard = (draft: Draft) => {
    removeDraft(pullRequest, draft.id);
    if (draft.draftId !== undefined) void actions.discardDrafts(pullRequest, [draft.draftId]);
  };
  const discardAll = () => {
    const ids = (review?.drafts ?? []).filter(draft => !draft.posted).flatMap(draft => (draft.draftId === undefined ? [] : [draft.draftId]));
    clearReview(pullRequest);
    void actions.discardDrafts(pullRequest, ids);
  };

  const tabs: Array<{ id: Tab; label: string }> = [
    { id: 'changes', label: t('review.changes') },
    { id: 'activity', label: `${t('review.activity')}${comments.length ? ` (${comments.length})` : ''}` },
    { id: 'review', label: `${t('review.drafts')}${review ? ` (${review.drafts.filter(draft => !draft.posted).length})` : ''}` },
  ];

  return (
    <Dialog label={t('review.label', { id: pullRequest.id })} onClose={onClose} className="flex h-[calc(100dvh-2rem)] w-[min(1040px,100%)] flex-col">
      <div className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-2xl border border-border-default bg-surface-raised shadow-xl">
        <div className="flex items-start gap-2 px-5 pb-3 pt-4">
          <div className="min-w-0 flex-1">
            <div className="flex flex-wrap items-center gap-2 text-xs text-text-tertiary">
              <span className="font-mono">{pullRequest.projectKey}/{pullRequest.slug} #{pullRequest.id}</span>
              {data && <span className="board-chip text-caption" data-tone={data.pullRequest.state === 'MERGED' ? 'ready' : data.pullRequest.state === 'DECLINED' ? 'blocked' : 'pending'}>{t(`pr.state.${data.pullRequest.state}`, { defaultValue: data.pullRequest.state })}</span>}
            </div>
            <h2 className="mt-1 break-words text-display font-semibold leading-snug tracking-[-0.012em] text-text-primary [text-wrap:balance]">{data?.pullRequest.title ?? t('review.loading')}</h2>
            {data && (
              <div className="mt-2 flex flex-wrap items-center gap-x-3 gap-y-1.5 text-xs text-text-secondary">
                <BranchPair from={data.pullRequest.fromRef.displayId} to={data.pullRequest.toRef.displayId} />
                {data.pullRequest.author && (
                  <span className="inline-flex items-center gap-1.5">
                    <Avatar name={nameOf(data.pullRequest.author.user)} size={18} />
                    {nameOf(data.pullRequest.author.user)}
                  </span>
                )}
                {(data.pullRequest.reviewers ?? []).map(reviewer => (
                  <span key={reviewer.user.name} className={`inline-flex items-center gap-1.5 ${statusTone(reviewer.status)}`}>
                    <Avatar name={nameOf(reviewer.user)} status={reviewer.status} size={18} />
                    {nameOf(reviewer.user)}: {t(`review.status.${reviewer.status ?? 'UNAPPROVED'}`)}
                  </span>
                ))}
              </div>
            )}
          </div>
          {open && (
            <Button variant="primary" onClick={() => void mergeNow()} disabled={merging || busy || vetoed || typeof version !== 'number'} title={mergeHint || undefined}>
              <ArrowsPointingInIcon width={14} height={14} aria-hidden="true" />
              {merging ? t('merge.merging') : t('merge.merge')}
            </Button>
          )}
          {/* The save dialog opens on the computer, so a paired device is not offered the export. */}
          {data && !isRemotePage() && (
            <button
              type="button"
              onClick={() => setExporting(true)}
              disabled={entries.length === 0}
              title={entries.length === 0 ? t('export.none') : undefined}
              className="flex shrink-0 items-center gap-1 rounded-md px-2 py-1 text-xs text-text-secondary hover:bg-surface-hover hover:text-text-primary disabled:opacity-50"
            >
              <DocumentArrowDownIcon width={14} height={14} aria-hidden="true" />
              {t('export.open')}
            </button>
          )}
          {url && (
            <button type="button" onClick={() => { void getAdapter().openUrl(url).catch(() => undefined); }} className="flex shrink-0 items-center gap-1 rounded-md px-2 py-1 text-xs text-text-secondary hover:bg-surface-hover hover:text-text-primary">
              <ArrowTopRightOnSquareIcon width={14} height={14} />
              {t('pr.openInBitbucket')}
            </button>
          )}
          <button type="button" onClick={onClose} aria-label={t('detail.close')} className="shrink-0 rounded-md p-1 text-text-secondary hover:bg-surface-hover hover:text-text-primary">
            <XMarkIcon width={16} height={16} />
          </button>
        </div>
        <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain" style={{ ['--board-tabs-height' as string]: '45px', scrollPaddingTop: 80 }}>
          {data && (
            <div className="px-5 pb-3">
              <MergeReadiness
                pullRequest={data.pullRequest}
                merge={data.merge}
                mergeError={data.mergeError}
                builds={data.builds?.values ?? null}
                buildsError={data.buildsError}
                review={live}
                language={i18n.language}
                usual={usual}
                showSummary={tab !== 'review'}
                // On the Review drafts tab the drafts and their own fix button are already on the screen.
                onOpenReview={tab !== 'review' ? () => setTab('review') : undefined}
                onFixBuilds={open ? () => setFixing('builds') : undefined}
                onFixReview={open && tab !== 'review' && fixEntries.length > 0 ? () => setFixing('all') : undefined}
              />
            </div>
          )}
          <div className="board-pr-tabs flex flex-wrap items-center gap-2 px-5 py-2">
            <Tabs look="segmented" size="sm" label={t('review.tabs')} value={tab} onSelect={setTab} items={tabs} />
            <span className="flex-1" />
            {/* The chosen comments, drafts and failed builds go to a new chat in a clone, on the
                pull request's branch: beside the tabs that hold them, in the row that stays in view. */}
            {open && (
              <Button
                size="sm"
                onClick={() => setFixing('all')}
                disabled={fixEntries.length === 0}
                title={fixEntries.length === 0 ? t('fix.none') : t('fix.openHint')}
                data-fix-open=""
              >
                <WrenchScrewdriverIcon width={14} height={14} aria-hidden="true" />
                {fixCount > 0 ? t('fix.openCount', { count: fixCount }) : t('fix.open')}
              </Button>
            )}
            {/* Fixing is the author's way, the verdicts the reviewer's: a line keeps them apart. */}
            {open && <span aria-hidden="true" className="mx-1 h-4 w-px bg-border-default" />}
            <button type="button" className={QUIET} data-verdict="APPROVED" disabled={busy || !data} onClick={() => void act(() => actions.setStatus(pullRequest, 'APPROVED'))}>
              <CheckIcon width={14} height={14} aria-hidden="true" />{t('review.approve')}
            </button>
            <button type="button" className={QUIET} data-verdict="NEEDS_WORK" disabled={busy || !data} onClick={() => void act(() => actions.setStatus(pullRequest, 'NEEDS_WORK'))}>
              <ExclamationTriangleIcon width={14} height={14} aria-hidden="true" />{t('review.needsWork')}
            </button>
            <button type="button" className={QUIET} disabled={busy || !data} onClick={() => void act(() => actions.setStatus(pullRequest, 'UNAPPROVED'))}>{t('review.clearVerdict')}</button>
          </div>
          <div className="space-y-3 px-5 py-3">
            {query.isLoading && <p className="text-sm text-text-secondary">{t('review.loading')}</p>}
            {(query.error || error) && <p role="alert" className="whitespace-pre-wrap text-sm text-state-error-fg">{error || messageOf(query.error)}</p>}
            {data && tab === 'changes' && (
              <DiffView diff={data.diff} onComment={(anchor, text) => actions.comment(pullRequest, text, anchor)} />
            )}
            {data && tab === 'activity' && (
              <>
                {data.pullRequest.description && (
                  <p className="whitespace-pre-wrap break-words rounded-xl border border-border-subtle bg-surface-sunken/50 p-3 text-sm text-text-primary">{data.pullRequest.description}</p>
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
                  <GrowingTextarea value={general} onChange={event => setGeneral(event.target.value)} minRows={3} aria-label={t('review.commentBox')} placeholder={t('review.generalPlaceholder')} className="w-full rounded-lg border border-border-control bg-surface-overlay px-2 py-1.5 text-sm text-text-primary" />
                  <div className="flex justify-end">
                    <Button variant="primary" size="sm" disabled={busy || !general.trim()} onClick={() => void act(async () => { await actions.comment(pullRequest, general.trim()); setGeneral(''); })}>{t('review.post')}</Button>
                  </div>
                </div>
              </>
            )}
            {data && tab === 'review' && (
              <>
                <p className="text-xs text-text-secondary">{t('review.hint')}</p>
                <div className="flex flex-wrap items-center gap-2">
                  <span className="text-xs font-medium text-text-secondary">{t('review.folder')}</span>
                  <ClonePicker pullRequest={pullRequest} projects={projects} names={project => displayNameOf(project, projectMeta)} picked={picked} value={folder} onChange={setFolder} onChoose={() => void chooseFolder()} />
                  <Button variant="primary" size="sm" onClick={() => void startReview()} disabled={reviewing}>
                    {reviewing ? t('review.reviewing') : review ? t('review.again') : t('review.start')}
                  </Button>
                  {review && <button type="button" className={QUIET} onClick={discardAll}>{t('review.clear')}</button>}
                </div>
                {running && (
                  <div className="board-progress-card flex flex-wrap items-start gap-x-5 gap-y-3 rounded-xl border border-border-subtle bg-surface-sunken/50 px-3 py-3" data-review-running={running.state}>
                    <AgentPresence view={running} language={i18n.language} />
                    <div className="min-w-[240px] flex-1">
                      <ReviewProgress view={running} variant="full" language={i18n.language} usual={usual} />
                      {/* A checkout review with no usual time known: say that it is the slow kind. */}
                      {running.state === 'reviewing' && running.source === 'agent' && usual.agent === null && (
                        <p className="mt-1 text-caption text-text-tertiary">{t('review.agentWorking')}</p>
                      )}
                    </div>
                  </div>
                )}
                {/* The failure's own words, unless they are already the alert above. */}
                {!running && live?.state === 'failed' && (live.error ?? '') !== error && (
                  <div className="rounded-xl border border-border-subtle px-3 py-2.5" data-review-failed="">
                    <ReviewProgress view={live} variant="full" language={i18n.language} />
                    <p className="mt-1 text-caption text-text-tertiary">{t('progress.failed.againHere')}</p>
                  </div>
                )}
                {review && (
                  <>
                    <div className="flex items-start gap-3 rounded-xl border border-border-subtle p-3" data-review-summary>
                      {review.score !== undefined && (
                        <ScoreRing score={review.score} tone={review.verdict === 'ready' ? 'ready' : review.verdict === 'blocked' ? 'blocked' : 'caution'} />
                      )}
                      <div className="min-w-0 flex-1">
                        {review.summary && <p className="whitespace-pre-wrap text-sm text-text-primary">{review.summary}</p>}
                        <p className="mt-1 text-caption text-text-tertiary">
                          {review.reviewedAt && <span className="me-1" data-reviewed="">{reviewedWords(review.reviewedAt, review.durationMs, i18n.language)}.</span>}
                          {sourceWords(review)}
                        </p>
                      </div>
                    </div>
                    {review.drafts.length === 0 && <p className="text-sm text-text-tertiary">{t('review.noDrafts')}</p>}
                    <ul className="space-y-2">
                      {review.drafts.map(draft => <DraftRow key={draft.id} draft={draft} pullRequest={pullRequest} onDiscard={discard} />)}
                    </ul>
                    {review.drafts.some(draft => !draft.posted) && (
                      <div className="flex flex-wrap justify-end gap-2">
                        {/* The other way out for a draft: a chat changes the code instead. */}
                        {open && (
                          <Button onClick={() => setFixing('all')} title={t('fix.openHint')} data-fix-drafts="">
                            <WrenchScrewdriverIcon width={14} height={14} aria-hidden="true" />
                            {t('fix.open')}
                          </Button>
                        )}
                        <Button variant="primary" onClick={() => void postChosen()} disabled={posting || chosen.length === 0}>
                          {posting ? t('review.posting') : t('review.postChosen', { chosen: chosen.length })}
                        </Button>
                      </div>
                    )}
                  </>
                )}
              </>
            )}
          </div>
        </div>
      </div>
      {confirmDialog}
      {fixing && data && (
        <FixCommentsDialog
          pullRequestRef={pullRequest}
          pullRequest={data.pullRequest}
          url={url}
          entries={fixEntries}
          focus={fixing === 'builds' ? 'builds' : undefined}
          onClose={() => setFixing(false)}
        />
      )}
      {exporting && data && (
        <ExportCommentsDialog
          pullRequestRef={pullRequest}
          pullRequest={data.pullRequest}
          url={url}
          review={review}
          entries={entries}
          onClose={() => setExporting(false)}
        />
      )}
    </Dialog>
  );
}
