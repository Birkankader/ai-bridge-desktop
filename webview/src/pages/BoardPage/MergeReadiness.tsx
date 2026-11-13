import { CheckIcon, ClockIcon, ExclamationTriangleIcon, XMarkIcon } from '@heroicons/react/16/solid';
import { useTranslation } from '@/i18n';
import type { BitbucketMergeCheck, BitbucketPullRequest, BitbucketReviewView } from '@/shared';
import { readinessOf, reviewIsCurrent, type Gate, type Readiness, type Tone } from './readiness';
import { AgentPresence, ScoreRing, useReviewerName } from './ReviewMarks';

const PIER: Record<Tone, typeof CheckIcon> = {
  ready: CheckIcon,
  caution: ExclamationTriangleIcon,
  blocked: XMarkIcon,
  pending: ClockIcon,
};

/** A gate lets the light through when it found nothing, or when it is reviewers who have not answered. */
function open(gate: Gate): boolean {
  return gate.tone === 'ready' || (gate.id === 'reviewers' && gate.tone === 'pending');
}

/** The number a ring shows for a review: the saved score, also while a newer review runs. */
export function scoreOf(view: BitbucketReviewView | null | undefined): number | null {
  return typeof view?.review?.score === 'number' ? view.review.score : null;
}

/** The colour a score is drawn in: the verdict's, or neutral for a review of an older commit. */
export function scoreTone(pullRequest: BitbucketPullRequest, view: BitbucketReviewView | null | undefined): Tone {
  const verdict = view?.review?.verdict;
  if (!verdict || !reviewIsCurrent(pullRequest, view)) return 'pending';
  return verdict === 'ready' ? 'ready' : verdict === 'blocked' ? 'blocked' : 'caution';
}

/** What the gates add up to, in a few words, for a tag on a list row. */
export function ReadinessTag({ readiness }: { readiness: Readiness }) {
  const { t } = useTranslation('board');
  return (
    <span data-tone={readiness.tone} data-readiness={readiness.tone} className="board-chip text-[11px]">
      {t(`ready.tag.${readiness.headline}`)}
    </span>
  );
}

/**
 * Whether a pull request can be merged, as one panel at the top of its page: the verdict in
 * words, the agent's score, and the crossing from the branch to its target with one pier per
 * gate. Bitbucket's own answers (conflicts, merge checks, reviewers) and the agent's opinion are
 * four separate gates, so the user always sees who says what.
 */
export function MergeReadiness({ pullRequest, merge, mergeError, review, language }: {
  pullRequest: BitbucketPullRequest;
  merge?: BitbucketMergeCheck | null;
  mergeError?: string | null;
  review: BitbucketReviewView | null;
  language: string;
}) {
  const { t } = useTranslation('board');
  const readiness = readinessOf({ pullRequest, merge, review });
  const reviewer = useReviewerName(review);
  const score = scoreOf(review);
  const working = review?.state === 'reviewing';
  const waiting = review?.state === 'queued';
  let lit = true;
  const blocker = readiness.blocker;
  const reason = readiness.tone === 'ready'
    ? t('ready.reason.ready')
    : readiness.tone === 'closed'
      ? t('ready.reason.closed')
      : blocker
        ? t(`ready.reason.${blocker.id}.${blocker.text}`, { ...blocker.values, reviewer, defaultValue: '' })
        : t('ready.reason.pending');

  return (
    <section aria-label={t('ready.label')} data-tone={readiness.tone} data-merge-readiness={readiness.tone} className="board-ready shrink-0">
      <div className="relative flex flex-wrap items-center gap-x-4 gap-y-3 px-4 pt-3.5">
        <ScoreRing
          score={score}
          tone={scoreTone(pullRequest, review)}
          size="lg"
          working={working}
          waiting={waiting}
          label={score === null ? t('ready.score.none') : t('ready.score.label', { score, reviewer })}
        />
        <div className="min-w-[200px] flex-1">
          <h3 className="board-ready__headline text-text-primary" data-readiness-headline>{t(`ready.headline.${readiness.headline}`)}</h3>
          <p className="mt-0.5 text-[13px] text-text-secondary">{reason}</p>
        </div>
        <AgentPresence view={review} language={language} />
      </div>
      <ol className="board-span relative px-4 pb-3.5 pt-4" aria-label={t('ready.gates')}>
        {readiness.gates.map(gate => {
          lit = lit && open(gate);
          const Pier = PIER[gate.tone];
          const text = t(`ready.gate.${gate.id}.${gate.text}`, { ...gate.values, reviewer });
          return (
            <li key={gate.id} className="board-gate" data-tone={gate.tone} data-gate={gate.id} data-lit={lit ? '' : undefined}>
              <span className="board-gate__deck" aria-hidden="true" />
              <span className={`board-gate__pier ${gate.working && working ? 'board-orbit' : ''}`} aria-hidden="true"><Pier /></span>
              <span className="board-gate__words mt-1.5 block min-w-0">
                <span className="board-gate__name block truncate text-[11px]">{t(`ready.gate.${gate.id}.name`)}</span>
                <span className="board-gate__text block text-[12px] leading-snug">{text}</span>
                {gate.details?.map(detail => (
                  <span key={detail} className="mt-0.5 block text-[11px] leading-snug text-text-secondary">{detail}</span>
                ))}
              </span>
            </li>
          );
        })}
      </ol>
      {mergeError && !merge && (
        <p className="relative border-t border-border-subtle px-4 py-1.5 text-[11px] text-text-tertiary">{t('ready.mergeUnknown', { error: mergeError })}</p>
      )}
    </section>
  );
}
