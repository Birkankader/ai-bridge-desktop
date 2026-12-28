import { useEffect, useId, useState, type CSSProperties, type ReactNode } from 'react';
import { ArrowTopRightOnSquareIcon, CheckIcon, ChevronDownIcon, ChevronUpIcon, ClockIcon, ExclamationTriangleIcon, MagnifyingGlassIcon, QuestionMarkCircleIcon, WrenchScrewdriverIcon, XMarkIcon } from '@heroicons/react/16/solid';
import { getAdapter } from '@/adapters';
import { useLedgerView } from '@/hooks/useLedgerView';
import { useTranslation } from '@/i18n';
import type { BitbucketBuildStatus, BitbucketMergeCheck, BitbucketParticipant, BitbucketPullRequest, BitbucketReviewView } from '@/shared';
import { BranchGlyph } from './IssueMarks';
import { pullRequestUrl } from './PullRequestDialog';
import { buildsUnknown, gateToOpen, isApprovalVeto, isFailedBuild, openRisks, readinessOf, reviewCaveats, reviewIsCurrent, type Gate, type GateId, type Readiness, type Tone } from './readiness';
import { AgentPresence, Avatar, ScoreRing, readDiffAlone, useReviewerName, useSourceWords } from './ReviewMarks';
import { ReviewProgress, reviewNeedsWords, useReviewedWords, type UsualDurations } from './ReviewProgress';

const PIER: Record<Tone, typeof CheckIcon> = {
  ready: CheckIcon,
  caution: ExclamationTriangleIcon,
  blocked: XMarkIcon,
  pending: ClockIcon,
};
const ACTION = 'board-gate-detail__action inline-flex items-center gap-1 rounded-md border border-border-default px-2 py-1 text-xs text-text-primary hover:bg-surface-hover';
const SUMMARY_LINES = 3;

/**
 * A gate lets the light through when it found nothing, or when it only waits for people to
 * approve: reviewers who have not answered, or a merge check that asks for their approvals. Builds
 * no build server reported, or that Bitbucket did not say, stand in nobody's way either.
 */
function open(gate: Gate): boolean {
  return gate.tone === 'ready'
    || (gate.tone === 'pending' && (
      gate.id === 'reviewers'
      || (gate.id === 'checks' && gate.text === 'approvals')
      || (gate.id === 'builds' && (gate.text === 'none' || gate.text === 'unknown'))
    ));
}

/** The number a ring shows for a review: the saved score, also while a newer review runs. */
export function scoreOf(view: BitbucketReviewView | null | undefined): number | null {
  return typeof view?.review?.score === 'number' ? view.review.score : null;
}

/**
 * The colour a score is drawn in: the verdict's, or neutral for a review of an older commit. A
 * review that did not look at everything is never drawn as a plain yes.
 */
export function scoreTone(pullRequest: BitbucketPullRequest, view: BitbucketReviewView | null | undefined): Tone {
  const verdict = view?.review?.verdict;
  if (!verdict || !reviewIsCurrent(pullRequest, view)) return 'pending';
  if (verdict === 'ready') return reviewCaveats(view?.review).length > 0 ? 'caution' : 'ready';
  return verdict === 'blocked' ? 'blocked' : 'caution';
}

/** What the gates add up to, in a few words, for a tag on a list row. */
export function ReadinessTag({ readiness }: { readiness: Readiness }) {
  const { t } = useTranslation('board');
  // A high score beside "Not ready" reads like a contradiction until the tag names the gate that
  // holds the merge back: "Not ready · merge check".
  const gate = (readiness.tone === 'blocked' || readiness.tone === 'caution') ? readiness.blocker?.id : undefined;
  // "Ready to merge" with something left to look at says it too: the review's risks, and builds
  // that nobody could name.
  const agent = readiness.gates.find(each => each.id === 'agent');
  const beside = readiness.tone !== 'ready' ? [] : [
    ...(agent?.text === 'risks' ? [t('ready.tagBeside.risks', { count: Number(agent.values?.count ?? 0) })] : []),
    ...(buildsUnknown(readiness) ? [t('ready.tagBeside.buildsUnknown')] : []),
  ];
  return (
    <span data-tone={readiness.tone} data-readiness={readiness.tone} data-blocker={gate} className="board-chip text-caption">
      {[t(`ready.tag.${readiness.headline}`), ...(gate ? [t(`ready.tagGate.${gate}`)] : []), ...beside].join(' · ')}
    </span>
  );
}

function OpenInBitbucket({ url }: { url: string | null }) {
  const { t } = useTranslation('board');
  if (!url) return null;
  return (
    <button type="button" className={ACTION} onClick={() => { void getAdapter().openUrl(url).catch(() => undefined); }}>
      <ArrowTopRightOnSquareIcon width={12} height={12} aria-hidden="true" />
      {t('pr.openInBitbucket')}
    </button>
  );
}

/** Bitbucket gave no merge answer: its words, as they came. */
function MissingAnswer({ error }: { error?: string | null }) {
  const { t } = useTranslation('board');
  if (!error) return null;
  return (
    <div className="board-gate-detail__block" data-detail-missing="">
      <p className="board-gate-detail__note">{t('gateDetail.missing')}</p>
      <p className="whitespace-pre-wrap break-words text-label text-text-primary">{error}</p>
    </div>
  );
}

function ConflictsDetail({ gate, mergeError, url }: { gate: Gate; mergeError?: string | null; url: string | null }) {
  const { t } = useTranslation('board');
  return (
    <>
      <p className="board-gate-detail__text">{t(`gateDetail.conflicts.${gate.text}`)}</p>
      {gate.text === 'unknown' && <MissingAnswer error={mergeError} />}
      <OpenInBitbucket url={url} />
    </>
  );
}

/** Every check the pull request does not pass, in Bitbucket's own words, drawn as text. */
function ChecksDetail({ gate, merge, mergeError, url }: { gate: Gate; merge?: BitbucketMergeCheck | null; mergeError?: string | null; url: string | null }) {
  const { t } = useTranslation('board');
  const vetoes = (merge?.vetoes ?? []).filter(veto => veto.summaryMessage || veto.detailedMessage);
  return (
    <>
      <p className="board-gate-detail__text">{t(`gateDetail.checks.${gate.text}`)}</p>
      {vetoes.map((veto, index) => {
        const title = veto.summaryMessage || veto.detailedMessage;
        const words = veto.summaryMessage && veto.detailedMessage && veto.detailedMessage !== veto.summaryMessage ? veto.detailedMessage : null;
        // A check that waits for approvals is drawn as waiting, not as a fault.
        const approvals = isApprovalVeto(veto);
        const Mark = approvals ? ClockIcon : XMarkIcon;
        return (
          <div key={`${index}:${title}`} className="board-gate-detail__block" data-veto={approvals ? 'approvals' : ''} data-tone={approvals ? 'pending' : 'blocked'}>
            <p className="board-gate-detail__title">
              <Mark width={12} height={12} aria-hidden="true" />
              <span className="min-w-0 break-words">{title}</span>
            </p>
            {words && <p className="mt-0.5 whitespace-pre-wrap break-words text-label text-text-secondary">{words}</p>}
          </div>
        );
      })}
      {gate.text === 'unknown' && <MissingAnswer error={mergeError} />}
      <OpenInBitbucket url={url} />
    </>
  );
}

const BUILD: Record<string, { tone: Tone; Icon: typeof CheckIcon }> = {
  SUCCESSFUL: { tone: 'ready', Icon: CheckIcon },
  FAILED: { tone: 'blocked', Icon: XMarkIcon },
  INPROGRESS: { tone: 'pending', Icon: ClockIcon },
};

/** A build server's page, opened only when it is a web address. */
function webAddress(url: string | undefined): string | null {
  return url && /^https?:\/\//i.test(url.trim()) ? url.trim() : null;
}

/** Every build the build servers reported for the branch's latest commit, failed ones first. */
function BuildsDetail({ gate, builds, buildsError, onFix }: {
  gate: Gate; builds?: BitbucketBuildStatus[] | null; buildsError?: string | null; onFix?: () => void;
}) {
  const { t } = useTranslation('board');
  const list = [...(builds ?? [])].sort((a, b) => Number(isFailedBuild(b)) - Number(isFailedBuild(a)));
  return (
    <>
      <p className="board-gate-detail__text">{t(`gateDetail.builds.${gate.text}`)}</p>
      {list.map((build, index) => {
        const { tone, Icon } = BUILD[build.state ?? ''] ?? { tone: 'pending' as Tone, Icon: QuestionMarkCircleIcon };
        const url = webAddress(build.url);
        const name = build.name || build.key || t('gateDetail.builds.unnamed');
        return (
          <div key={`${index}:${build.key ?? name}`} className="board-gate-detail__block" data-build={build.key ?? ''} data-tone={tone}>
            <p className="board-gate-detail__title">
              <Icon width={12} height={12} aria-hidden="true" />
              <span className="min-w-0 break-words">{name}</span>
              <span className="text-caption font-normal text-text-tertiary">{t(`gateDetail.builds.state.${build.state ?? ''}`, { defaultValue: build.state ?? '' })}</span>
            </p>
            {build.description && <p className="mt-0.5 whitespace-pre-wrap break-words text-label text-text-secondary">{build.description}</p>}
            {url && (
              <button type="button" className={`${ACTION} mt-1`} onClick={() => { void getAdapter().openUrl(url).catch(() => undefined); }}>
                <ArrowTopRightOnSquareIcon width={12} height={12} aria-hidden="true" />
                {t('gateDetail.builds.open')}
              </button>
            )}
          </div>
        );
      })}
      {/* With the builds of the saved review in their place, that Bitbucket did not answer now is still said. */}
      <MissingAnswer error={buildsError} />
      {gate.text === 'failed' && onFix && (
        <button type="button" className={ACTION} onClick={onFix} data-fix-builds="">
          <WrenchScrewdriverIcon width={12} height={12} aria-hidden="true" />
          {t('gateDetail.builds.fix')}
        </button>
      )}
    </>
  );
}

const VERDICT: Record<NonNullable<BitbucketParticipant['status']>, { tone: Tone; Icon: typeof CheckIcon }> = {
  APPROVED: { tone: 'ready', Icon: CheckIcon },
  NEEDS_WORK: { tone: 'caution', Icon: ExclamationTriangleIcon },
  UNAPPROVED: { tone: 'pending', Icon: ClockIcon },
};

function ReviewersDetail({ reviewers }: { reviewers: BitbucketParticipant[] }) {
  const { t } = useTranslation('board');
  if (reviewers.length === 0) return <p className="board-gate-detail__text">{t('gateDetail.reviewers.none')}</p>;
  return (
    <div className="flex flex-wrap gap-x-5 gap-y-2">
      {reviewers.map(reviewer => {
        const status = reviewer.status ?? 'UNAPPROVED';
        const { tone, Icon } = VERDICT[status] ?? VERDICT.UNAPPROVED;
        const name = reviewer.user.displayName ?? reviewer.user.name;
        return (
          <div key={reviewer.user.name} className="flex min-w-0 items-center gap-2" data-reviewer={reviewer.user.name} data-tone={tone}>
            <Avatar name={name} status={reviewer.status} size={22} />
            <span className="min-w-0 leading-tight">
              <span className="block truncate text-label font-medium text-text-primary">{name}</span>
              <span className="board-gate-detail__verdict">
                <Icon width={12} height={12} aria-hidden="true" />
                {t(`review.status.${status}`, { defaultValue: status })}
              </span>
            </span>
          </div>
        );
      })}
    </div>
  );
}

/**
 * What the app's own review found, short: the full review is on the Review drafts tab. A review of
 * the latest commit that asks for changes offers to fix them in a chat, beside the way to its drafts.
 */
function AgentDetail({ pullRequest, view, language, showSummary, onOpenReview, onFix, onReviewBranch }: {
  pullRequest: BitbucketPullRequest; view: BitbucketReviewView | null; language: string; showSummary: boolean; onOpenReview?: () => void; onFix?: () => void; onReviewBranch?: () => void;
}) {
  const { t } = useTranslation('board');
  const reviewedWords = useReviewedWords();
  const sourceWords = useSourceWords();
  const review = view?.review ?? null;
  const state = view?.state ?? 'none';
  const error = view?.error?.trim();
  const counts = review?.counts;
  // That its findings were not checked, or not to the end, is in the line that says who read it.
  const caveats = reviewCaveats(review).filter(caveat => caveat.id !== 'unaudited' && caveat.id !== 'auditCut');
  const shortCommit = review?.commit?.slice(0, 7);
  const summary = (review?.summary ?? '').split('\n').map(line => line.trim()).filter(Boolean).slice(0, SUMMARY_LINES).join('\n');
  const reviewed = reviewedWords(review?.reviewedAt, review?.durationMs, language);
  const fixable = Boolean(onFix && review && review.verdict && review.verdict !== 'ready' && reviewIsCurrent(pullRequest, view));
  return (
    <>
      {state === 'failed' && (
        <p className="board-gate-detail__title" data-tone="caution" data-detail-failure="">
          <ExclamationTriangleIcon width={12} height={12} aria-hidden="true" />
          <span className="min-w-0 whitespace-pre-wrap break-words">{error ? t('progress.failed.reason', { error }) : t('progress.failed.unknown')}</span>
        </p>
      )}
      {state === 'reviewing' && <p className="board-gate-detail__text">{t(review ? 'gateDetail.agent.runningAgain' : 'gateDetail.agent.running')}</p>}
      {state === 'queued' && <p className="board-gate-detail__text">{t(review ? 'gateDetail.agent.queuedAgain' : 'gateDetail.agent.queued')}</p>}
      {!review && (state === 'none' || state === 'done') && <p className="board-gate-detail__text">{t('gateDetail.agent.none')}</p>}
      {review && (
        <>
          <div className="flex flex-wrap items-center gap-1.5">
            {typeof review.score === 'number' && <span className="me-1 text-label font-semibold text-text-primary">{t('gateDetail.agent.score', { score: review.score })}</span>}
            {counts && (['bug', 'risk', 'nit'] as const).map(kind => (
              <span key={kind} className="board-chip text-caption" data-count={kind} data-tone={counts[kind] > 0 ? (kind === 'bug' ? 'blocked' : kind === 'risk' ? 'caution' : 'pending') : 'pending'}>
                {t(`gateDetail.agent.counts.${kind}`, { count: counts[kind] })}
              </span>
            ))}
            {counts && (counts.unused ?? 0) > 0 && (
              <span className="board-chip text-caption" data-count="unused" data-tone="pending" title={t('findings.kindHint.unused')}>
                {t('gateDetail.agent.counts.unused', { count: counts.unused })}
              </span>
            )}
          </div>
          {caveats.map(caveat => (
            <p key={caveat.id} className="board-gate-detail__title" data-tone="caution" data-detail-caveat={caveat.id} title={caveat.files?.join('\n') || undefined}>
              <ExclamationTriangleIcon width={12} height={12} aria-hidden="true" />
              <span className="min-w-0">{caveat.id === 'partial' ? t('gateDetail.agent.partial') : t(`ready.caveat.${caveat.id}`, { count: caveat.count })}</span>
            </p>
          ))}
          {!reviewIsCurrent(pullRequest, view) && (
            <p className="board-gate-detail__title" data-tone="caution" data-detail-stale="">
              <ExclamationTriangleIcon width={12} height={12} aria-hidden="true" />
              <span className="min-w-0">{t('gateDetail.agent.stale')}</span>
            </p>
          )}
          {showSummary && summary && <p className="board-gate-detail__summary" data-detail-summary="">{summary}</p>}
          <p className="board-gate-detail__note">
            {reviewed && <span>{reviewed}. </span>}
            {sourceWords(review)}{' '}
            {t(review.commit ? 'gateDetail.agent.ownAt' : 'gateDetail.agent.own', { commit: shortCommit })}
          </p>
        </>
      )}
      {(fixable || onOpenReview || onReviewBranch) && (
        <div className="flex flex-wrap gap-2">
          {onReviewBranch && (
            <button type="button" className={ACTION} onClick={onReviewBranch} data-review-branch="">
              <MagnifyingGlassIcon width={12} height={12} aria-hidden="true" />
              {t('gateDetail.agent.reviewBranch')}
            </button>
          )}
          {fixable && (
            <button type="button" className={ACTION} onClick={onFix} data-fix-review="">
              <WrenchScrewdriverIcon width={12} height={12} aria-hidden="true" />
              {t('gateDetail.agent.fix')}
            </button>
          )}
          {onOpenReview && (
            <button type="button" className={ACTION} onClick={onOpenReview}>{t('gateDetail.agent.open')}</button>
          )}
        </div>
      )}
    </>
  );
}

/**
 * Whether a pull request can be merged, as one panel at the top of its page: the verdict in
 * words, the agent's score, what a running review is doing, and the crossing from the branch to
 * its target with one pier per gate. Bitbucket's own answers (conflicts, merge checks, the builds
 * reported to it, reviewers) and the agent's opinion are five separate gates, so the user always
 * sees who says what.
 *
 * Every gate opens: its detail (Bitbucket's own words for a check, each build, each reviewer's verdict, what
 * the review found) appears under the crossing, one at a time. The first gate that blocks or
 * cautions is open when the panel arrives.
 *
 * `compact` (the Review drafts tab, whose work is the findings): one line with the headline and
 * each gate as a small mark, and an arrow that opens the whole panel. The agent's gate does not
 * open by itself there, because the review is on the tab below it.
 */
export function MergeReadiness({ pullRequest, merge, mergeError, builds, buildsError, review, language, usual, showSummary = true, compact = false, onOpenReview, onFixBuilds, onFixReview, onReviewBranch }: {
  pullRequest: BitbucketPullRequest;
  merge?: BitbucketMergeCheck | null;
  mergeError?: string | null;
  /**
   * The builds of the branch's latest commit; null when they are not known. With `buildsError`
   * Bitbucket did not answer now, and they are the ones the saved review ended with.
   */
  builds?: BitbucketBuildStatus[] | null;
  buildsError?: string | null;
  review: BitbucketReviewView | null;
  language: string;
  /** What a review usually takes, from the saved ones. */
  usual?: UsualDurations;
  /** False while the review's summary is already on the screen (the Review drafts tab). */
  showSummary?: boolean;
  /** One line until the user opens it (the Review drafts tab). */
  compact?: boolean;
  /** Takes the user to the Review drafts tab. */
  onOpenReview?: () => void;
  /** Opens a new chat that fixes the failed builds. */
  onFixBuilds?: () => void;
  /** Opens a new chat that fixes the comments and drafts, offered while the review asks for changes. */
  onFixReview?: () => void;
  /** Starts a review that reads the branch, offered when the saved review read the diff alone. */
  onReviewBranch?: () => void;
}) {
  const { t } = useTranslation('board');
  const ledger = useLedgerView();
  const readiness = readinessOf({ pullRequest, merge, builds, review });
  const reviewer = useReviewerName(review);
  const reviewedWords = useReviewedWords();
  const detailId = useId();
  const [opened, setOpened] = useState<GateId | null>(() => {
    const gate = gateToOpen(readiness);
    return compact && gate === 'agent' ? null : gate;
  });
  const [expanded, setExpanded] = useState(false);
  // Coming to the Review drafts tab: the panel is one line again, and the review's own detail
  // gives way to the review on the tab.
  useEffect(() => {
    if (!compact) return;
    setExpanded(false);
    setOpened(gate => (gate === 'agent' ? null : gate));
  }, [compact]);
  const score = scoreOf(review);
  const partial = readDiffAlone(review?.review);
  const working = review?.state === 'reviewing';
  const waiting = review?.state === 'queued';
  const failed = review?.state === 'failed';
  const url = pullRequestUrl(pullRequest);
  let lit = true;
  const blocker = readiness.blocker;
  // Ready says what is left open too: the review's risks, and builds nobody could name. A review
  // that did not look at everything is no part of a ready pull request.
  const risks = openRisks(review?.review);
  const readyWords = [
    risks > 0 ? t('ready.reason.readyRisks', { count: risks }) : t('ready.reason.ready'),
    ...(buildsUnknown(readiness) ? [t('ready.reason.readyBuildsUnknown')] : []),
  ].join(' ');
  const reason = readiness.tone === 'ready'
    ? readyWords
    : readiness.tone === 'closed'
      ? t('ready.reason.closed')
      : blocker
        ? t(`ready.reason.${blocker.id}.${blocker.text}`, { ...blocker.values, reviewer, defaultValue: '' })
        : t('ready.reason.pending');
  // A finished review says when it was made and how long it took.
  const presence = !working && !waiting && !failed && review?.review?.reviewedAt
    ? reviewedWords(review.review.reviewedAt, review.review.durationMs, language)
    : null;
  const textOf = (gate: Gate) => t(`ready.gate.${gate.id}.${gate.text}`, { ...gate.values, reviewer });
  const openGate = readiness.gates.find(gate => gate.id === opened) ?? null;
  const openIndex = openGate ? readiness.gates.indexOf(openGate) : 0;
  // The failure is said once: in the agent's detail when that is open, else under the headline.
  const says = reviewNeedsWords(review) && !(failed && opened === 'agent');
  let detail: ReactNode = null;
  if (openGate?.id === 'conflicts') detail = <ConflictsDetail gate={openGate} mergeError={merge ? null : mergeError} url={url} />;
  if (openGate?.id === 'checks') detail = <ChecksDetail gate={openGate} merge={merge} mergeError={merge ? null : mergeError} url={url} />;
  if (openGate?.id === 'builds') detail = <BuildsDetail gate={openGate} builds={builds} buildsError={buildsError} onFix={onFixBuilds} />;
  if (openGate?.id === 'reviewers') detail = <ReviewersDetail reviewers={pullRequest.reviewers ?? []} />;
  if (openGate?.id === 'agent') detail = <AgentDetail pullRequest={pullRequest} view={review} language={language} showSummary={showSummary} onOpenReview={onOpenReview} onFix={onFixReview} onReviewBranch={onReviewBranch} />;

  if (compact && !expanded) {
    return (
      <section
        aria-label={t('ready.label')}
        data-tone={readiness.tone}
        data-merge-readiness={readiness.tone}
        data-compact=""
        className="board-ready board-ready--compact shrink-0"
      >
        <div className="relative flex flex-wrap items-center gap-x-4 gap-y-2 px-4 py-2.5">
          <div className="min-w-[180px] flex-1">
            <h3 className="board-ready__headline text-text-primary" data-readiness-headline>{t(`ready.headline.${readiness.headline}`)}</h3>
            <p className="truncate text-caption text-text-secondary" title={reason}>{reason}</p>
          </div>
          <ol className="board-ready__marks" aria-label={t('ready.gates')}>
            {readiness.gates.map(gate => {
              const Pier = PIER[gate.tone];
              return (
                <li key={gate.id} data-tone={gate.tone} data-gate={gate.id} title={`${t(`ready.gate.${gate.id}.name`)}: ${textOf(gate)}`}>
                  <Pier aria-hidden="true" />
                  <span className="truncate">{textOf(gate)}</span>
                </li>
              );
            })}
          </ol>
          <button
            type="button"
            className="board-ready__toggle"
            aria-expanded={false}
            aria-label={t('ready.expand')}
            title={t('ready.expand')}
            onClick={() => setExpanded(true)}
          >
            <ChevronDownIcon aria-hidden="true" />
          </button>
        </div>
      </section>
    );
  }

  const span = (
      <ol className="board-span relative px-4 pb-3.5 pt-4" aria-label={t('ready.gates')}>
        {readiness.gates.map(gate => {
          lit = lit && open(gate);
          const Pier = PIER[gate.tone];
          const isOpen = gate.id === opened;
          return (
            <li key={gate.id} className="board-gate" data-tone={gate.tone} data-gate={gate.id} data-lit={lit ? '' : undefined} data-open={isOpen ? '' : undefined}>
              <span className="board-gate__deck" aria-hidden="true" />
              <button
                type="button"
                className="board-gate-detail-toggle"
                aria-expanded={isOpen}
                aria-controls={isOpen ? detailId : undefined}
                onClick={() => setOpened(isOpen ? null : gate.id)}
              >
                <span className={`board-gate__pier ${gate.working && working ? 'board-orbit' : ''}`} aria-hidden="true"><Pier /></span>
                <span className="board-gate__words mt-1.5 block min-w-0">
                  <span className="board-gate__name block truncate text-caption">{t(`ready.gate.${gate.id}.name`)}</span>
                  <span className="board-gate__text block text-label leading-snug">{textOf(gate)}</span>
                  <span className="board-gate-detail-hint">
                    {t('gateDetail.details')}
                    <ChevronDownIcon width={12} height={12} aria-hidden="true" />
                  </span>
                </span>
              </button>
            </li>
          );
        })}
      </ol>
  );

  return (
    <section
      aria-label={t('ready.label')}
      data-tone={readiness.tone}
      data-merge-readiness={readiness.tone}
      className="board-ready shrink-0"
      style={{ ['--gate-count' as string]: readiness.gates.length } as CSSProperties}
    >
      {ledger ? (
        // The Ledger page: the score is the ring beside the title, so this is the margin's word,
        // the headline and who read it, as the mockup sets them.
        <div className="board-ready__lead">
          <span className="board-ready__mg" aria-hidden="true">{t('ready.margin')}</span>
          <div className="min-w-0">
            <div className="board-ready__line">
              <h3 className="board-ready__headline text-text-primary" data-readiness-headline>{t(`ready.headline.${readiness.headline}`)}</h3>
              <AgentPresence view={review} language={language} status={presence} />
            </div>
            <p className="board-ready__reason">{reason}</p>
          </div>
        </div>
      ) : (
      <div className="relative flex flex-wrap items-center gap-x-4 gap-y-3 px-4 pt-3.5">
        <ScoreRing
          score={score}
          tone={scoreTone(pullRequest, review)}
          size="lg"
          working={working}
          waiting={waiting}
          partial={partial}
          label={(score === null ? t('ready.score.none') : t('ready.score.label', { score, reviewer })) + (partial ? ` ${t('ready.score.partialLabel')}` : '')}
        />
        <div className="min-w-[200px] flex-1">
          <h3 className="board-ready__headline text-text-primary" data-readiness-headline>{t(`ready.headline.${readiness.headline}`)}</h3>
          <p className="mt-0.5 text-body text-text-secondary">{reason}</p>
        </div>
        <AgentPresence view={review} language={language} status={presence} />
        {compact && (
          <button
            type="button"
            className="board-ready__toggle"
            aria-expanded
            aria-label={t('ready.collapse')}
            title={t('ready.collapse')}
            onClick={() => setExpanded(false)}
          >
            <ChevronUpIcon aria-hidden="true" />
          </button>
        )}
      </div>
      )}
      {says && (
        <div className="board-progress-slot relative px-4 pt-3" data-review-words={review?.state}>
          <ReviewProgress view={review} variant="full" language={language} usual={usual} />
          {failed && onOpenReview && (
            <button type="button" className={`${ACTION} mt-2`} onClick={onOpenReview}>{t('gateDetail.agent.open')}</button>
          )}
        </div>
      )}
      {ledger ? (
        <div className="board-cross" data-all-lit={readiness.gates.every(open) ? '' : undefined}>
          <span className="board-cross__end" title={pullRequest.fromRef.displayId}>
            <BranchGlyph size={13} />
            <span className="board-cross__branch">{pullRequest.fromRef.displayId}</span>
          </span>
          {span}
          <span className="board-cross__end" title={pullRequest.toRef.displayId}>
            <span className="board-cross__target" aria-hidden="true" />
            <span className="board-cross__branch">{pullRequest.toRef.displayId}</span>
          </span>
        </div>
      ) : span}
      {openGate && (
        <div
          key={openGate.id}
          id={detailId}
          role="region"
          aria-label={t('gateDetail.label', { gate: t(`ready.gate.${openGate.id}.name`) })}
          className="board-gate-detail relative"
          data-gate-detail={openGate.id}
          data-tone={openGate.tone}
          style={{ ['--gate-index' as string]: openIndex } as CSSProperties}
        >
          {detail}
        </div>
      )}
      {/* Bitbucket's missing answer is said once: here, or in the open detail of a gate it left empty. */}
      {mergeError && !merge && opened !== 'conflicts' && opened !== 'checks' && (
        <p className="relative border-t border-border-subtle px-4 py-1.5 text-caption text-text-tertiary">{t('ready.mergeUnknown', { error: mergeError })}</p>
      )}
    </section>
  );
}
