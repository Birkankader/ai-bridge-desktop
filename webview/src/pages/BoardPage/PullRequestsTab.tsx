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
import { ReadinessTag, scoreOf, scoreTone } from './MergeReadiness';
import { PullRequestView } from './PullRequestView';
import { readinessOf, reviewKey, type Readiness } from './readiness';
import { Avatar, BranchPair, ScoreRing, ago } from './ReviewMarks';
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

function Row({ pullRequest, view, onOpen, language }: {
  pullRequest: BitbucketPullRequest; view: BitbucketReviewView | null; onOpen: (ref: PullRequestRef) => void; language: string;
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
        className="board-pr flex w-full items-center gap-3 py-3 pe-3 ps-4 text-start focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-border-focus"
      >
        <ScoreRing score={scoreOf(view)} tone={scoreTone(pullRequest, view)} working={working} waiting={waiting}>
          {working ? <AgentMark name={view?.agent ?? null} size="sm" /> : undefined}
        </ScoreRing>
        <span className="min-w-0 flex-1">
          <span className="flex flex-wrap items-center gap-x-2 gap-y-1 text-[11px] text-text-tertiary">
            <span className="font-mono">{ref ? `${ref.projectKey}/${ref.slug} #${ref.id}` : `#${pullRequest.id}`}</span>
            {working
              ? <span className="board-agent__status" data-working="">{t('prs.reading', { reviewer: view?.agent || t('ready.reviewer.model') })}</span>
              : <ReadinessTag readiness={readiness} />}
          </span>
          <span className="mt-1 block break-words text-[14px] font-medium leading-snug text-text-primary">{pullRequest.title}</span>
          <span className="mt-1.5 flex flex-wrap items-center gap-x-3 gap-y-1 text-[11px] text-text-tertiary">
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
        </span>
        {reviewers.length > 0 && (
          <span className="board-avatars flex shrink-0 items-center" title={t('prs.verdicts', { approved, needsWork, total: reviewers.length })}>
            <span className="sr-only">{t('prs.verdicts', { approved, needsWork, total: reviewers.length })}</span>
            {reviewers.slice(0, SHOWN_REVIEWERS).map(each => <Avatar key={each.user.name} name={nameOf(each.user)} status={each.status} />)}
            {reviewers.length > SHOWN_REVIEWERS && <span className="ps-2 text-[11px] text-text-tertiary">+{reviewers.length - SHOWN_REVIEWERS}</span>}
          </span>
        )}
      </button>
    </li>
  );
}

function List({ title, query, reviews, onOpen }: {
  title: string; query: ReturnType<typeof usePullRequests>; reviews: Reviews; onOpen: (ref: PullRequestRef) => void;
}) {
  const { t, i18n } = useTranslation('board');
  const values = query.data?.values ?? [];
  return (
    <section aria-label={title} className="min-w-0 flex-1 basis-[360px]">
      <h2 className="mb-2.5 flex items-center gap-2 text-[13px] font-semibold text-text-primary">
        {title}
        {query.data && <span className="board-column__count text-[11px] font-normal text-text-secondary">{values.length}</span>}
      </h2>
      {query.isLoading && <p className="text-sm text-text-secondary">{t('prs.loading')}</p>}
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
            />
          );
        })}
      </ul>
    </section>
  );
}

/**
 * The lane above the lists: who reviews the pull requests, whether it is reading now, what it has
 * found so far, and the switch that stops it from starting reviews by itself.
 */
function ReviewLane({ pullRequests, reviews, autoReview, known, onRefresh, refreshing }: {
  pullRequests: BitbucketPullRequest[]; reviews: Reviews; autoReview: boolean; known: boolean; onRefresh: () => void; refreshing: boolean;
}) {
  const { t } = useTranslation('board');
  const setAutoReview = useSetAutoReview();
  const [saving, setSaving] = useState(false);
  const rows = pullRequests.map(pullRequest => {
    const ref = refOf(pullRequest);
    const view = ref ? reviews?.[reviewKey(ref)] ?? null : null;
    return { view, readiness: readinessOfRow(pullRequest, view) };
  });
  const reading = rows.filter(row => row.view?.state === 'reviewing');
  const inLine = rows.filter(row => row.view?.state === 'queued').length;
  const count = (tone: Readiness['tone']) => rows.filter(row => row.readiness.tone === tone).length;
  const agent = reading[0]?.view?.agent ?? rows.find(row => row.view?.review?.agent)?.view?.review?.agent ?? null;
  const status = !autoReview
    ? t('lane.off')
    : reading.length > 0
      ? t('lane.reading', { reviewer: agent || t('ready.reviewer.model'), reading: reading.length, waiting: inLine })
      : t('lane.idle');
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
          <p className="board-agent__name text-[14px] text-text-primary">{t('lane.title')}</p>
          <p className="board-agent__status text-[12px] text-text-secondary" data-working={reading.length > 0 ? '' : undefined}>{status}</p>
        </div>
      </div>
      <dl className="flex items-end gap-5">
        {(['ready', 'caution', 'blocked'] as const).map(tone => (
          <div key={tone} data-tone={tone} data-lane-count={tone}>
            <dd className="board-lane__count" style={{ color: 'rgb(var(--tone-rgb))' }}>{count(tone)}</dd>
            <dt className="mt-1 text-[11px] text-text-secondary">{t(`lane.count.${tone}`)}</dt>
          </div>
        ))}
      </dl>
      <div className="flex items-center gap-2">
        <label className="flex items-center gap-2 text-[12px] text-text-secondary">
          <ToggleSwitch size="small" checked={autoReview} disabled={saving || !known} onChange={next => void toggle(next)} ariaLabel={t('lane.auto')} />
          <span aria-hidden="true">{t('lane.auto')}</span>
        </label>
        <button type="button" onClick={onRefresh} disabled={refreshing} title={t('refresh')} aria-label={t('refresh')} className="rounded-md p-1.5 text-text-secondary hover:bg-surface-hover hover:text-text-primary disabled:opacity-50">
          <ArrowPathIcon width={16} height={16} className={refreshing ? 'animate-spin' : undefined} />
        </button>
      </div>
    </section>
  );
}

/**
 * The user's open pull requests on the Bitbucket server: those waiting for their review and those
 * they opened. Each is reviewed by the app as it is listed (unless the user turned that off), and
 * its row shows the agent's score and whether it looks ready to merge. A row opens the pull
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
        known={reviews.data !== undefined}
        refreshing={toReview.isFetching || mine.isFetching}
        onRefresh={() => { void client.invalidateQueries({ queryKey: [MessageType.GET_BITBUCKET_PULL_REQUESTS] }); }}
      />
      <div className="flex min-h-0 flex-1 flex-wrap content-start gap-x-5 gap-y-6 overflow-y-auto px-4 py-4">
        <List title={t('prs.toReview')} query={toReview} reviews={reviews.data?.reviews} onOpen={setOpen} />
        <List title={t('prs.mine')} query={mine} reviews={reviews.data?.reviews} onOpen={setOpen} />
        {open && <PullRequestView pullRequest={open} onClose={() => setOpen(null)} />}
      </div>
    </>
  );
}
