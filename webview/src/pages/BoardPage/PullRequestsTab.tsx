import { useMemo, useRef, useState } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import toast from 'react-hot-toast';
import { ArrowPathIcon, ChatBubbleLeftIcon, MagnifyingGlassIcon, XMarkIcon } from '@heroicons/react/24/outline';
import { AgentMark } from '@/components/Identity';
import { Select } from '@/components/Select';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useNow } from '@/hooks/useNow';
import { useTranslation } from '@/i18n';
import { MessageType, type BitbucketPullRequest, type BitbucketReviewView } from '@/shared';
import { Route } from '@/router/routes';
import { openSettingsAt } from '@/utils/openSettingsAt';
import { CountSkeleton, LoadingStatus, PullRequestListSkeleton } from './BoardSkeletons';
import {
  PULL_REQUEST_SORTS,
  pullRequestMatches,
  readPullRequestSort,
  scoreFrom,
  sortPullRequests,
  useSlashToFocus,
  wordsOf,
  writePullRequestSort,
  type PullRequestSort,
} from './boardFilter';
import { pullRequestNamed } from './explanation/chapters';
import { ExplainedList, NamedPullRequest, explanationMatches } from './explanation/ExplainedList';
import { ExplanationPage } from './explanation/ExplanationPage';
import { useExplanations } from './explanation/useExplanations';
import { ReadinessTag, scoreOf, scoreTone } from './MergeReadiness';
import { PullRequestTalk } from './PullRequestTalk';
import { PullRequestView } from './PullRequestView';
import { buildsOf, readinessOf, reviewIsCurrent, reviewKey, type Readiness } from './readiness';
import { Avatar, BranchPair, ReviewerMark, ScoreRing, ago, readDiffAlone, reviewTeamOf, useReviewerName } from './ReviewMarks';
import { ReviewProgress, usualDurations, useReviewClock, useStageWords, type UsualDurations } from './ReviewProgress';
import { REVIEWS_QUERY_KEY, refOf, useAutoReview, useReviews, useSetAutoReview } from './useReviews';
import { useRefreshOnReturn } from './useRefreshOnReturn';
import { messageOf, usePullRequests, type ListedPullRequest, type PullRequestRef } from './useWork';
import { Button, ICON_BUTTON_CLASS } from '@/components/Button';
import { useLedgerView } from '@/hooks/useLedgerView';

export { refOf };

type Reviews = Record<string, BitbucketReviewView> | undefined;
const SHOWN_REVIEWERS = 4;
/** What the tab asks again when the user comes back to the window: both lists, the reviews and what was said on the user's own. */
const ASKED_ON_RETURN = [[MessageType.GET_BITBUCKET_PULL_REQUESTS], REVIEWS_QUERY_KEY, [MessageType.GET_BITBUCKET_PULL_REQUEST_ACTIVITIES]];

function nameOf(user: { displayName?: string; name: string } | undefined): string {
  return user?.displayName ?? user?.name ?? '';
}

function readinessOfRow(pullRequest: ListedPullRequest, view: BitbucketReviewView | null): Readiness {
  // A row has no merge check of its own: the one Bitbucket gave when the review ended stands in,
  // and so do the builds when the server did not count them for the list. One of an older commit
  // says nothing of this one: a conflict may be gone, or new.
  const review = reviewIsCurrent(pullRequest, view) ? view?.review : null;
  return readinessOf({ pullRequest, merge: review?.merge, builds: buildsOf(pullRequest.builds, pullRequest, view), review: view });
}

function Row({ pullRequest, view, onOpen, onOpenTalk, language, usual }: {
  pullRequest: ListedPullRequest; view: BitbucketReviewView | null; onOpen: (ref: PullRequestRef) => void; language: string; usual: UsualDurations;
  /** A pull request of the user's own: what others said on it is listed under the row, and opens its activity. */
  onOpenTalk?: (ref: PullRequestRef) => void;
}) {
  const { t } = useTranslation('board');
  const ledger = useLedgerView();
  const ref = refOf(pullRequest);
  const reviewers = pullRequest.reviewers ?? [];
  const approved = reviewers.filter(each => each.status === 'APPROVED').length;
  const needsWork = reviewers.filter(each => each.status === 'NEEDS_WORK').length;
  const readiness = readinessOfRow(pullRequest, view);
  const working = view?.state === 'reviewing';
  const waiting = view?.state === 'queued';
  const comments = pullRequest.properties?.commentCount ?? 0;
  const author = nameOf(pullRequest.author?.user);
  const reviewer = useReviewerName(view);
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
        {/* The Ledger view's margin: the pull request's number over when it last moved. */}
        {ledger && (
          <span className="board-pr__mg" aria-hidden="true">
            <span>#{pullRequest.id}</span>
            {pullRequest.updatedDate && <span>{ago(pullRequest.updatedDate, language)}</span>}
          </span>
        )}
        <ScoreRing
          score={scoreOf(view)}
          tone={scoreTone(pullRequest, view)}
          working={working}
          waiting={waiting}
          partial={readDiffAlone(view?.review)}
          title={readDiffAlone(view?.review) ? t('ready.score.partial') : undefined}
        >
          {working ? <ReviewerMark view={view} size="sm" /> : undefined}
        </ScoreRing>
        <span className="min-w-0 flex-1">
          <span className="flex flex-wrap items-center gap-x-2 gap-y-1 text-caption text-text-tertiary">
            <span className="font-mono">{ref ? `${ref.projectKey}/${ref.slug} #${ref.id}` : `#${pullRequest.id}`}</span>
            {working
              ? <span className="board-agent__status" data-working="">{t('prs.reading', { reviewer })}</span>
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
      {onOpenTalk && <PullRequestTalk pullRequest={pullRequest} language={language} onOpen={onOpenTalk} />}
    </li>
  );
}

function List({ title, query, values, filtering, reviews, onOpen, onOpenTalk, usual, rows }: {
  title: string; query: ReturnType<typeof usePullRequests>;
  /** The user's own pull requests: each lists what others said on it. */
  onOpenTalk?: (ref: PullRequestRef) => void;
  /** The list's pull requests as the search and the order leave them. */
  values: ListedPullRequest[];
  /** The search has text: the count says how many of the list it kept. */
  filtering: boolean;
  reviews: Reviews; onOpen: (ref: PullRequestRef) => void; usual: UsualDurations;
  /** How many rows stand in for the list while it loads. */
  rows: number;
}) {
  const { t, i18n } = useTranslation('board');
  const total = query.data?.values?.length ?? 0;
  return (
    <section aria-label={title} className="min-w-0 flex-1 basis-[360px]">
      <h2 className="mb-2.5 flex items-center gap-2 text-body font-semibold text-text-primary">
        {title}
        {query.data && (
          <span className="board-column__count text-caption font-normal text-text-secondary">
            {filtering && values.length !== total ? t('prs.countFiltered', { shown: values.length, total }) : total}
          </span>
        )}
      </h2>
      {query.isLoading && <><LoadingStatus text={t('prs.loading')} /><PullRequestListSkeleton rows={rows} /></>}
      {query.error && <p role="alert" className="whitespace-pre-wrap text-sm text-state-error-fg">{messageOf(query.error)}</p>}
      {query.data && total === 0 && <p className="board-column__empty px-3 py-6 text-center text-sm">{t('prs.none')}</p>}
      {query.data && total > 0 && values.length === 0 && <p className="board-column__empty px-3 py-6 text-center text-sm" data-search-empty="">{t('prs.noMatch')}</p>}
      <ul className="space-y-2.5">
        {values.map(pullRequest => {
          const ref = refOf(pullRequest);
          return (
            <Row
              key={`${pullRequest.toRef?.repository?.slug}:${pullRequest.id}`}
              pullRequest={pullRequest}
              view={ref ? reviews?.[reviewKey(ref)] ?? null : null}
              onOpen={onOpen}
              onOpenTalk={onOpenTalk}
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
  const reviewer = useReviewerName(view);
  const team = reviewTeamOf(view);
  return (
    <button
      type="button"
      onClick={onOpen}
      data-crew-unit={pullRequest.id}
      data-stage={view.stage}
      data-review-team={team?.id}
      title={pullRequest.title}
      aria-label={t('crew.unit', { id: pullRequest.id, reviewer, step })}
      className="board-crew__unit focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-border-focus"
    >
      <span className="board-orbit inline-grid" style={{ ['--orbit-radius' as string]: team ? '999px' : '8px' }}>
        <ReviewerMark view={view} size="sm" />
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
  pullRequests: ListedPullRequest[]; reviews: Reviews; autoReview: boolean; atOnce?: number; known: boolean;
  /** The core is being asked for the reviews and has not answered yet. */
  asking: boolean;
  /** The lists and the reviews have both arrived: the counts are of something. */
  counted: boolean;
  onRefresh: () => void; refreshing: boolean;
  onOpen: (ref: PullRequestRef) => void;
}) {
  const { t, i18n } = useTranslation('board');
  const setAutoReview = useSetAutoReview();
  const [saving, setSaving] = useState(false);
  const rows = pullRequests.map(pullRequest => {
    const ref = refOf(pullRequest);
    const view = ref ? reviews?.[reviewKey(ref)] ?? null : null;
    return { pullRequest, ref, view, readiness: readinessOfRow(pullRequest, view) };
  });
  const reading = rows.filter(row => row.view?.state === 'reviewing');
  const waiting = rows.filter(row => row.view?.state === 'queued');
  const inLine = waiting.length;
  const count = (tone: Readiness['tone']) => rows.filter(row => row.readiness.tone === tone).length;
  const agent = reading[0]?.view?.agent ?? rows.find(row => row.view?.review?.agent)?.view?.review?.agent ?? null;
  // While a team of the user's reads, the lane wears its mark; otherwise the reviewing agent's.
  const leadTeam = reading[0]?.view ? reviewTeamOf(reading[0].view) : null;
  // The gateway asked a review for a long wait: the waiting ones say until when the line rests,
  // and the clock takes the words away when that time comes.
  const rests = waiting.map(row => Date.parse(row.view?.restUntil ?? '')).filter(at => !Number.isNaN(at));
  const now = useNow(rests.length > 0);
  const restUntil = rests.length > 0 ? Math.max(...rests) : null;
  const resting = restUntil !== null && restUntil > now
    ? t('lane.resting', { time: new Date(restUntil).toLocaleTimeString(i18n.language, { hour: '2-digit', minute: '2-digit' }) })
    : '';
  const several = typeof atOnce === 'number' && atOnce > 0 ? ` ${t('crew.atOnce', { count: atOnce })}` : '';
  const status = reading.length > 0
    ? `${t('crew.working', { reading: reading.length, waiting: inLine })}${several}${resting ? ` ${resting}` : ''}`
    : resting ? `${resting} ${t('crew.waiting', { waiting: inLine })}`
      : autoReview ? t('lane.idle') : t('lane.off');
  const toggle = async (enabled: boolean) => {
    setSaving(true);
    try { await setAutoReview(enabled); } catch (error) { toast.error(messageOf(error)); } finally { setSaving(false); }
  };
  return (
    <section aria-label={t('lane.label')} data-review-lane={reading.length > 0 ? 'reading' : autoReview ? 'idle' : 'off'} className="board-lane mx-4 mt-3 flex shrink-0 flex-wrap items-center gap-x-6 gap-y-3 px-4 py-3">
      <div className="flex min-w-[240px] flex-1 items-center gap-3">
        <span className={reading.length > 0 ? 'board-orbit inline-grid' : 'inline-grid'} style={{ ['--orbit-radius' as string]: leadTeam ? '999px' : '11px' }}>
          {leadTeam ? <ReviewerMark view={reading[0]?.view} size="md" /> : <AgentMark name={agent} size="md" />}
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
 * request for reading, commenting, a verdict and a review. A search narrows both lists by what their
 * rows show, the order is the user's choice (kept for the next visit), and the lists are asked for
 * again when the user comes back to the window after a while.
 */
export function PullRequestsTab({ connected, url }: { connected: boolean; url: string | null }) {
  const { t } = useTranslation('board');
  const client = useQueryClient();
  const [open, setOpen] = useState<PullRequestRef | null>(null);
  // A comment under a row opens its pull request on the activity; the row, on its changes.
  const [openOn, setOpenOn] = useState<'changes' | 'activity'>('changes');
  const openAt = (ref: PullRequestRef, on: 'changes' | 'activity' = 'changes') => { setOpenOn(on); setOpen(ref); };
  // Read from the list or by its address, without opening the pull request first.
  const [explaining, setExplaining] = useState<PullRequestRef | null>(null);
  const explanations = useExplanations(connected);
  const [search, setSearch] = useState('');
  const [sort, setSort] = useState<PullRequestSort>(readPullRequestSort);
  const searchField = useRef<HTMLInputElement>(null);
  useSlashToFocus(searchField, connected);
  useRefreshOnReturn(ASKED_ON_RETURN, connected);
  const toReview = usePullRequests('REVIEWER', connected);
  const mine = usePullRequests('AUTHOR', connected);
  const reviews = useReviews(connected, true);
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
  const named = useMemo(() => pullRequestNamed(search, url), [search, url]);
  // The address of one pull request filters nothing away: it is offered above the lists.
  const words = useMemo(() => (named ? [] : wordsOf(search)), [named, search]);
  const explained = useMemo(() => (explanations.data ?? []).filter(each => explanationMatches(each, words)), [explanations.data, words]);
  const reviewed = reviews.data?.reviews;
  const arrange = useMemo(() => (list: ListedPullRequest[] | undefined) => sortPullRequests(
    (list ?? []).filter(pullRequest => pullRequestMatches(pullRequest, words)),
    sort,
    pullRequest => { const ref = refOf(pullRequest); return scoreFrom(reviewed, ref ? reviewKey(ref) : null); },
  ), [words, sort, reviewed]);
  const toReviewShown = useMemo(() => arrange(toReview.data?.values), [arrange, toReview.data]);
  const mineShown = useMemo(() => arrange(mine.data?.values), [arrange, mine.data]);
  const sortOptions = useMemo(() => PULL_REQUEST_SORTS.map(each => ({ value: each, label: t(`prs.sort.${each}`) })), [t]);
  const pickSort = (next: string) => {
    const chosen = PULL_REQUEST_SORTS.find(each => each === next) ?? 'updated';
    setSort(chosen);
    writePullRequestSort(chosen);
  };

  if (!connected) {
    return (
      <div className="mx-auto mt-16 max-w-md space-y-3 px-4 text-center">
        <h2 className="text-base font-semibold text-text-primary">{t('prs.setupTitle')}</h2>
        <p className="text-sm text-text-secondary">{url ? t('setup.noToken', { url }) : t('prs.noAddress')}</p>
        <Button variant="primary" onClick={() => void openSettingsAt(Route.SETTINGS_INTEGRATIONS, { settingId: 'bitbucket-connection' })}>
          {t('setup.open')}
        </Button>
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
        onOpen={ref => openAt(ref)}
        refreshing={toReview.isFetching || mine.isFetching || reviews.isFetching}
        onRefresh={() => {
          void client.invalidateQueries({ queryKey: [MessageType.GET_BITBUCKET_PULL_REQUESTS] });
          void client.invalidateQueries({ queryKey: REVIEWS_QUERY_KEY });
        }}
      />
      <div className="flex shrink-0 flex-wrap items-center gap-2 px-4 pt-3" data-pr-tools="">
        <div className="board-query flex h-[34px] min-w-[min(100%,240px)] max-w-[480px] flex-1 items-center gap-1.5 pe-1 ps-2.5" data-pr-search="">
          <MagnifyingGlassIcon width={14} height={14} className="shrink-0 text-text-tertiary" aria-hidden="true" />
          <input
            ref={searchField}
            value={search}
            onChange={event => setSearch(event.target.value)}
            onKeyDown={event => {
              if (event.key === 'Escape' && search) { event.preventDefault(); setSearch(''); }
              if (event.key === 'Enter' && named) { event.preventDefault(); openAt(named); }
            }}
            aria-label={t('prs.search.label')}
            placeholder={t('prs.search.placeholder')}
            spellCheck={false}
            className="h-full min-w-0 flex-1 border-0 bg-transparent px-0.5 text-label text-text-primary outline-none placeholder:text-text-tertiary"
          />
          {search
            ? (
              <button type="button" onClick={() => { setSearch(''); searchField.current?.focus(); }} aria-label={t('prs.search.clear')} title={t('prs.search.clear')} className={`${ICON_BUTTON_CLASS} !h-6 !w-6 !rounded-md`}>
                <XMarkIcon width={14} height={14} aria-hidden="true" />
              </button>
            )
            : <kbd className="board-query__label" aria-hidden="true">/</kbd>}
        </div>
        <div className="flex items-center gap-1.5">
          <span className="ps-1 text-label text-text-secondary">{t('prs.sort.label')}</span>
          <Select
            value={sort}
            options={sortOptions}
            onChange={pickSort}
            ariaLabel={t('prs.sort.label')}
            className="board-query h-[34px] min-w-[170px] px-2.5 text-label text-text-primary"
          />
        </div>
      </div>
      {named && <NamedPullRequest pullRequest={named} onOpen={() => openAt(named)} onExplain={() => setExplaining(named)} />}
      <div className="flex min-h-0 flex-1 flex-wrap content-start gap-x-5 gap-y-6 overflow-y-auto px-4 py-4">
        <List title={t('prs.toReview')} query={toReview} values={toReviewShown} filtering={words.length > 0} reviews={reviewed} onOpen={ref => openAt(ref)} usual={usual} rows={3} />
        <List title={t('prs.mine')} query={mine} values={mineShown} filtering={words.length > 0} reviews={reviewed} onOpen={ref => openAt(ref)} onOpenTalk={ref => openAt(ref, 'activity')} usual={usual} rows={2} />
        {open && <PullRequestView key={reviewKey(open)} pullRequest={open} initialTab={openOn} onClose={() => setOpen(null)} />}
        <ExplainedList explanations={explained} onOpen={setExplaining} />
        {explaining && <ExplanationPage key={reviewKey(explaining)} pullRequest={explaining} onClose={() => setExplaining(null)} />}
      </div>
    </>
  );
}
