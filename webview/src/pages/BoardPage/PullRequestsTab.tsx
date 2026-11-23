import { useMemo, useState } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import toast from 'react-hot-toast';
import { ArrowPathIcon, ChatBubbleLeftIcon } from '@heroicons/react/24/outline';
import { AgentMark } from '@/components/Identity';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useTranslation } from '@/i18n';
import { MessageType, type BitbucketPullRequest, type BitbucketReviewView } from '@/shared';
import { Route } from '@/router/routes';
import { openSettingsAt } from '@/utils/openSettingsAt';
import { CountSkeleton, LoadingStatus, PullRequestListSkeleton } from './BoardSkeletons';
import { ReadinessTag, scoreOf, scoreTone } from './MergeReadiness';
import { PullRequestView } from './PullRequestView';
import { readinessOf, reviewIsCurrent, reviewKey, type Readiness } from './readiness';
import { Avatar, BranchPair, ScoreRing, ago } from './ReviewMarks';
import { ReviewProgress, usualDurations, useReviewClock, useStageWords, type UsualDurations } from './ReviewProgress';
import { refOf, useAutoReview, useReviews, useSetAutoReview } from './useReviews';
import { messageOf, usePullRequests, type PullRequestRef } from './useWork';

export { refOf };

type Reviews = Record<string, BitbucketReviewView> | undefined;
const SHOWN_REVIEWERS = 4;

function nameOf(user: { displayName?: string; name: string } | undefined): string {
  return user?.displayName ?? user?.name ?? '';
}

function readinessOfRow(pullRequest: BitbucketPullRequest, view: BitbucketReviewView | null): Readiness {
  // A row has no merge check of its own: the one Bitbucket gave when the review ended stands in.
  return readinessOf({ pullRequest, merge: view?.review?.merge ?? null, review: view });
}

function Row({ pullRequest, view, onOpen, language, usual }: {
  pullRequest: BitbucketPullRequest; view: BitbucketReviewView | null; onOpen: (ref: PullRequestRef) => void; language: string; usual: UsualDurations;
}) {
  const { t } = useTranslation('board');
  const ref = refOf(pullRequest);
  const reviewers = pullRequest.reviewers ?? [];
  const approved = reviewers.filter(each => each.status === 'APPROVED').length;
  const needsWork = reviewers.filter(each => each.status === 'NEEDS_WORK').length;
  const readiness = readinessOfRow(pullRequest, view);
  const working = view?.state === 'reviewing';
  const waiting = view?.state === 'queued';
  const comments = pullRequest.properties?.commentCount ?? 0;
  const author = nameOf(pullRequest.author?.user);
  return (
    <li>
      <button
        type="button"
        disabled={!ref}
        onClick={() => ref && onOpen(ref)}
        data-tone={readiness.tone}
        data-pull-request={pullRequest.id}
        data-review-state={view?.state ?? 'none'}
        className="board-pr board-progress-row flex w-full items-center gap-3 py-3 pe-3 ps-4 text-start focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-border-focus"
      >
        <ScoreRing score={scoreOf(view)} tone={scoreTone(pullRequest, view)} working={working} waiting={waiting}>
          {working ? <AgentMark name={view?.agent ?? null} size="sm" /> : undefined}
        </ScoreRing>
        <span className="min-w-0 flex-1">
          <span className="flex flex-wrap items-center gap-x-2 gap-y-1 text-caption text-text-tertiary">
            <span className="font-mono">{ref ? `${ref.projectKey}/${ref.slug} #${ref.id}` : `#${pullRequest.id}`}</span>
            {working
              ? <span className="board-agent__status" data-working="">{t('prs.reading', { reviewer: view?.agent || t('ready.reviewer.model') })}</span>
              : <ReadinessTag readiness={readiness} />}
          </span>
          <span className="mt-1 block break-words text-title font-medium leading-snug text-text-primary">{pullRequest.title}</span>
          <span className="mt-1.5 flex flex-wrap items-center gap-x-3 gap-y-1 text-caption text-text-tertiary">
            <BranchPair from={pullRequest.fromRef?.displayId} to={pullRequest.toRef?.displayId} />
            {author && <span>{author}</span>}
            {pullRequest.updatedDate && <span title={new Date(pullRequest.updatedDate).toLocaleString(language)}>{ago(pullRequest.updatedDate, language)}</span>}
            {comments > 0 && (
              <span className="inline-flex items-center gap-1" title={t('prs.comments', { comments })}>
                <ChatBubbleLeftIcon width={12} height={12} aria-hidden="true" />
                <span aria-hidden="true">{comments}</span>
                <span className="sr-only">{t('prs.comments', { comments })}</span>
              </span>
            )}
          </span>
          {/* The review's own line: its steps while it runs, its place in line, when it was made, or why it failed. */}
          <span className="mt-1.5 block empty:hidden">
            <ReviewProgress view={view} variant="compact" language={language} usual={usual} stale={!reviewIsCurrent(pullRequest, view)} />
          </span>
        </span>
        {reviewers.length > 0 && (
          <span className="board-avatars flex shrink-0 items-center" title={t('prs.verdicts', { approved, needsWork, total: reviewers.length })}>
            <span className="sr-only">{t('prs.verdicts', { approved, needsWork, total: reviewers.length })}</span>
            {reviewers.slice(0, SHOWN_REVIEWERS).map(each => <Avatar key={each.user.name} name={nameOf(each.user)} status={each.status} />)}
            {reviewers.length > SHOWN_REVIEWERS && <span className="ps-2 text-caption text-text-tertiary">+{reviewers.length - SHOWN_REVIEWERS}</span>}
          </span>
        )}
      </button>
    </li>
  );
}

function List({ title, query, reviews, onOpen, usual, rows }: {
  title: string; query: ReturnType<typeof usePullRequests>; reviews: Reviews; onOpen: (ref: PullRequestRef) => void; usual: UsualDurations;
  /** How many rows stand in for the list while it loads. */
  rows: number;
}) {
  const { t, i18n } = useTranslation('board');
  const values = query.data?.values ?? [];
  return (
    <section aria-label={title} className="min-w-0 flex-1 basis-[360px]">
      <h2 className="mb-2.5 flex items-center gap-2 text-body font-semibold text-text-primary">
        {title}
        {query.data && <span className="board-column__count text-caption font-normal text-text-secondary">{values.length}</span>}
      </h2>
      {query.isLoading && <><LoadingStatus text={t('prs.loading')} /><PullRequestListSkeleton rows={rows} /></>}
      {query.error && <p role="alert" className="whitespace-pre-wrap text-sm text-state-error-fg">{messageOf(query.error)}</p>}
      {query.data && values.length === 0 && <p className="board-column__empty px-3 py-6 text-center text-sm">{t('prs.none')}</p>}
      <ul className="space-y-2.5">
        {values.map(pullRequest => {
          const ref = refOf(pullRequest);
          return (
            <Row
              key={`${pullRequest.toRef?.repository?.slug}:${pullRequest.id}`}
              pullRequest={pullRequest}
              view={ref ? reviews?.[reviewKey(ref)] ?? null : null}
              onOpen={onOpen}
              language={i18n.language}
              usual={usual}
            />
          );
        })}
      </ul>
    </section>
  );
}

/** One agent of the crew: the pull request it reads now, the step it is at, and its clock. It opens that pull request. */
function CrewUnit({ pullRequest, view, onOpen }: { pullRequest: BitbucketPullRequest; view: BitbucketReviewView; onOpen: () => void }) {
  const { t } = useTranslation('board');
  const stageWords = useStageWords();
  const time = useReviewClock(view);
  const step = stageWords(view);
  const reviewer = view.agent || t('ready.reviewer.model');
  return (
    <button
      type="button"
      onClick={onOpen}
      data-crew-unit={pullRequest.id}
      data-stage={view.stage}
      title={pullRequest.title}
      aria-label={t('crew.unit', { id: pullRequest.id, reviewer, step })}
      className="board-crew__unit focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-border-focus"
    >
      <span className="board-orbit inline-grid" style={{ ['--orbit-radius' as string]: '8px' }}>
        <AgentMark name={view.agent ?? null} size="sm" />
      </span>
      <span className="min-w-0 leading-tight">
        <span className="flex items-baseline gap-1.5">
          <span className="board-crew__id">#{pullRequest.id}</span>
          {time && <span className="board-crew__clock">{time}</span>}
        </span>
        <span className="board-crew__step">{step}</span>
      </span>
    </button>
  );
}

/**
 * The lane above the lists: who reviews the pull requests, what they have found so far, and the
 * switch that stops reviews from starting by themselves. While reviews run it shows the crew: one
 * unit per pull request that is being read now, then how many wait.
 */
function ReviewLane({ pullRequests, reviews, autoReview, atOnce, known, asking, counted, onRefresh, refreshing, onOpen }: {
  pullRequests: BitbucketPullRequest[]; reviews: Reviews; autoReview: boolean; atOnce?: number; known: boolean;
  /** The core is being asked for the reviews and has not answered yet. */
  asking: boolean;
  /** The lists and the reviews have both arrived: the counts are of something. */
  counted: boolean;
  onRefresh: () => void; refreshing: boolean;
  onOpen: (ref: PullRequestRef) => void;
}) {
  const { t } = useTranslation('board');
  const setAutoReview = useSetAutoReview();
  const [saving, setSaving] = useState(false);
  const rows = pullRequests.map(pullRequest => {
    const ref = refOf(pullRequest);
    const view = ref ? reviews?.[reviewKey(ref)] ?? null : null;
    return { pullRequest, ref, view, readiness: readinessOfRow(pullRequest, view) };
  });
  const reading = rows.filter(row => row.view?.state === 'reviewing');
  const inLine = rows.filter(row => row.view?.state === 'queued').length;
  const count = (tone: Readiness['tone']) => rows.filter(row => row.readiness.tone === tone).length;
  const agent = reading[0]?.view?.agent ?? rows.find(row => row.view?.review?.agent)?.view?.review?.agent ?? null;
  const several = typeof atOnce === 'number' && atOnce > 0 ? ` ${t('crew.atOnce', { atOnce })}` : '';
  const status = reading.length > 0
    ? `${t('crew.working', { reading: reading.length, waiting: inLine })}${several}`
    : autoReview ? t('lane.idle') : t('lane.off');
  const toggle = async (enabled: boolean) => {
    setSaving(true);
    try { await setAutoReview(enabled); } catch (error) { toast.error(messageOf(error)); } finally { setSaving(false); }
  };
  return (
    <section aria-label={t('lane.label')} data-review-lane={reading.length > 0 ? 'reading' : autoReview ? 'idle' : 'off'} className="board-lane mx-4 mt-3 flex shrink-0 flex-wrap items-center gap-x-6 gap-y-3 px-4 py-3">
      <div className="flex min-w-[240px] flex-1 items-center gap-3">
        <span className={reading.length > 0 ? 'board-orbit inline-grid' : 'inline-grid'} style={{ ['--orbit-radius' as string]: '11px' }}>
          <AgentMark name={agent} size="md" />
        </span>
        <div className="min-w-0">
          <p className="board-agent__name text-title text-text-primary">{t('lane.title')}</p>
          {/* Whether it reviews by itself is the core's to say: until it has, the line says nothing. */}
          {asking
            ? <span className="board-skel mt-1.5 h-[9px] w-56 max-w-full" aria-hidden="true" />
            : <p className="board-agent__status text-label text-text-secondary" data-working={reading.length > 0 ? '' : undefined}>{status}</p>}
        </div>
      </div>
      <dl className="flex items-end gap-5" aria-busy={counted ? undefined : true}>
        {(['ready', 'caution', 'blocked'] as const).map(tone => (
          <div key={tone} data-tone={tone} data-lane-count={tone}>
            <dd className="board-lane__count" style={{ color: 'rgb(var(--tone-rgb))' }}>{counted ? count(tone) : <CountSkeleton />}</dd>
            <dt className="mt-1 text-caption text-text-secondary">{t(`lane.count.${tone}`)}</dt>
          </div>
        ))}
      </dl>
      <div className="flex items-center gap-2">
        <label className="flex items-center gap-2 text-label text-text-secondary">
          <ToggleSwitch size="small" checked={autoReview} disabled={saving || !known} onChange={next => void toggle(next)} ariaLabel={t('lane.auto')} />
          <span aria-hidden="true">{t('lane.auto')}</span>
        </label>
        <button type="button" onClick={onRefresh} disabled={refreshing} title={t('refresh')} aria-label={t('refresh')} className="rounded-md p-1.5 text-text-secondary hover:bg-surface-hover hover:text-text-primary disabled:opacity-50">
          <ArrowPathIcon width={16} height={16} className={refreshing ? 'animate-spin' : undefined} />
        </button>
      </div>
      {reading.length > 0 && (
        <div className="board-crew" role="group" aria-label={t('crew.label')} data-crew={reading.length}>
          {reading.map(row => row.view && row.ref && (
            <CrewUnit key={reviewKey(row.ref)} pullRequest={row.pullRequest} view={row.view} onOpen={() => row.ref && onOpen(row.ref)} />
          ))}
          {inLine > 0 && <span className="board-crew__more" data-crew-waiting={inLine}>{t('crew.waiting', { waiting: inLine })}</span>}
        </div>
      )}
    </section>
  );
}

/**
 * The user's open pull requests on the Bitbucket server: those waiting for their review and those
 * they opened. Each is reviewed by the app (unless the user turned that off): the core looks them
 * up by itself every few minutes, and the list hands over what it shows too. Each row shows the agent's score and whether it looks ready to merge. A row opens the pull
 * request for reading, commenting, a verdict and a review.
 */
export function PullRequestsTab({ connected, url }: { connected: boolean; url: string | null }) {
  const { t } = useTranslation('board');
  const client = useQueryClient();
  const [open, setOpen] = useState<PullRequestRef | null>(null);
  const toReview = usePullRequests('REVIEWER', connected);
  const mine = usePullRequests('AUTHOR', connected);
  const reviews = useReviews(connected);
  const listed = useMemo(() => {
    const seen = new Set<string>();
    return [...(toReview.data?.values ?? []), ...(mine.data?.values ?? [])].filter(pullRequest => {
      const ref = refOf(pullRequest);
      const key = ref ? reviewKey(ref) : `#${pullRequest.id}`;
      if (seen.has(key)) return false;
      seen.add(key);
      return true;
    });
  }, [toReview.data, mine.data]);
  // Until the core says whether it reviews by itself, nothing is handed to it.
  const autoReview = reviews.data?.autoReview ?? false;
  const usual = useMemo(() => usualDurations(reviews.data?.reviews), [reviews.data?.reviews]);
  useAutoReview(listed, connected && reviews.data !== undefined && autoReview);

  if (!connected) {
    return (
      <div className="mx-auto mt-16 max-w-md space-y-3 px-4 text-center">
        <h2 className="text-base font-semibold text-text-primary">{t('prs.setupTitle')}</h2>
        <p className="text-sm text-text-secondary">{url ? t('setup.noToken', { url }) : t('prs.noAddress')}</p>
        <button type="button" onClick={() => void openSettingsAt(Route.SETTINGS_INTEGRATIONS)} className="rounded-md bg-accent-primary px-3 py-1.5 text-sm text-accent-primary-fg hover:bg-accent-primary-hover">
          {t('setup.open')}
        </button>
      </div>
    );
  }
  return (
    <>
      <ReviewLane
        pullRequests={listed}
        reviews={reviews.data?.reviews}
        autoReview={autoReview}
        atOnce={reviews.data?.atOnce}
        known={reviews.data !== undefined}
        asking={reviews.isLoading}
        // A list that failed is not waited for: its error is said where the list would be.
        counted={!toReview.isLoading && !mine.isLoading && !reviews.isLoading}
        onOpen={setOpen}
        refreshing={toReview.isFetching || mine.isFetching}
        onRefresh={() => { void client.invalidateQueries({ queryKey: [MessageType.GET_BITBUCKET_PULL_REQUESTS] }); }}
      />
      <div className="flex min-h-0 flex-1 flex-wrap content-start gap-x-5 gap-y-6 overflow-y-auto px-4 py-4">
        <List title={t('prs.toReview')} query={toReview} reviews={reviews.data?.reviews} onOpen={setOpen} usual={usual} rows={3} />
        <List title={t('prs.mine')} query={mine} reviews={reviews.data?.reviews} onOpen={setOpen} usual={usual} rows={2} />
        {open && <PullRequestView pullRequest={open} onClose={() => setOpen(null)} />}
      </div>
    </>
  );
}
