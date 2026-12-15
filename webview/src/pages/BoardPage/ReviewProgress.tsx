import { CheckIcon, ClockIcon, ExclamationTriangleIcon } from '@heroicons/react/16/solid';
import { useNow } from '@/hooks/useNow';
import { useTranslation } from '@/i18n';
import type { BitbucketReviewStage, BitbucketReviewView } from '@/shared';
import { ago } from './ReviewMarks';

type Source = NonNullable<BitbucketReviewView['source']>;

const DIFF_STEPS: readonly BitbucketReviewStage[] = ['pullRequest', 'diff', 'model', 'drafts', 'merge'];
const CHECKOUT_STEPS: readonly BitbucketReviewStage[] = ['pullRequest', 'diff', 'fetch', 'checkout', 'model', 'verify', 'drafts', 'merge'];

/** The steps of a review in order: of the diff alone, or with a checkout the agent reads. */
export function stepsOf(source: BitbucketReviewView['source']): readonly BitbucketReviewStage[] {
  return source === 'agent' ? CHECKOUT_STEPS : DIFF_STEPS;
}

/** A running time as a clock: `0:07`, `1:05`, `1:02:09`. The same in every language. */
export function clock(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const seconds = String(total % 60).padStart(2, '0');
  return hours > 0 ? `${hours}:${String(minutes).padStart(2, '0')}:${seconds}` : `${minutes}:${seconds}`;
}

/** A time that has ended, in the user's language: `38 sec`, `2 min 5 sec`, `38 sn.` */
export function durationWords(ms: number, language: string): string {
  const total = Math.max(1, Math.round(ms / 1000));
  const part = (value: number, unit: 'minute' | 'second') => (
    new Intl.NumberFormat(language, { style: 'unit', unit, unitDisplay: 'short' }).format(value)
  );
  const minutes = Math.floor(total / 60);
  const seconds = total % 60;
  if (minutes === 0) return part(seconds, 'second');
  return seconds === 0 ? part(minutes, 'minute') : `${part(minutes, 'minute')} ${part(seconds, 'second')}`;
}

/** What a review of each kind usually takes, in milliseconds, or null where too few are known. */
export type UsualDurations = Record<Source, number | null>;

const ENOUGH_TO_SAY = 3;

function middleOf(values: number[]): number | null {
  if (values.length < ENOUGH_TO_SAY) return null;
  const sorted = [...values].sort((a, b) => a - b);
  const middle = Math.floor(sorted.length / 2);
  return sorted.length % 2 ? sorted[middle] : (sorted[middle - 1] + sorted[middle]) / 2;
}

/**
 * The middle `durationMs` of the saved reviews, per kind: a review of the diff takes seconds, one
 * in a checkout minutes, so the two are never mixed. A review of the diff that the agent's failed
 * attempt came before is neither kind and counts for none. With fewer than three known, nothing is
 * said.
 */
export function usualDurations(reviews: Record<string, BitbucketReviewView> | undefined): UsualDurations {
  const known: Record<Source, number[]> = { model: [], agent: [] };
  for (const view of Object.values(reviews ?? {})) {
    const review = view.review;
    if (review && !review.fallback && typeof review.durationMs === 'number' && review.durationMs > 0) known[review.source]?.push(review.durationMs);
  }
  return { model: middleOf(known.model), agent: middleOf(known.agent) };
}

/** "About" means rounded: to the second when short, to five seconds, then to half minutes. */
function rounded(ms: number): number {
  const seconds = ms / 1000;
  const step = seconds < 20 ? 1 : seconds < 120 ? 5 : 30;
  return Math.max(1, Math.round(seconds / step) * step) * 1000;
}

/** Past this many times the usual, the expectation is no longer said: only the clock is honest. */
const NO_LONGER_USUAL = 2;

/**
 * From this long without a frame from the provider, a running reply is said to be silent. A model
 * that streams sends many frames a second, its thinking included; a gateway that holds the answer
 * back sends none.
 */
export const SILENT_AFTER_MS = 30_000;

/**
 * How long the provider has said nothing, while a diff review waits for the model's reply: since
 * its last frame, or since the request went out when none came yet. Null at any other step, and
 * for an agent's review, whose model the page does not hear.
 */
export function silenceOf(view: BitbucketReviewView, now: number): { ms: number; heard: boolean } | null {
  if (view.state !== 'reviewing' || view.stage !== 'model' || view.source === 'agent') return null;
  const heard = elapsed(view.heardAt, now);
  if (heard !== null) return { ms: heard, heard: true };
  const asked = elapsed(view.stageSince, now);
  return asked === null ? null : { ms: asked, heard: false };
}

/** The kinds of provider failure a review waits out that the page has words for. */
const WAIT_KINDS = new Set(['rate', 'server', 'network']);

/**
 * A running review that waits out a provider failure: why, in words, the provider's own words, and
 * how long until it asks again (zero once that time came and the request is out). Null when it
 * does not wait.
 */
export function waitOf(view: BitbucketReviewView, now: number): { kind: string; error: string; attempt: number; leftMs: number } | null {
  const waiting = view.state === 'reviewing' ? view.waiting : undefined;
  if (!waiting) return null;
  const at = Date.parse(waiting.retryAt);
  return {
    kind: WAIT_KINDS.has(waiting.kind) ? waiting.kind : 'other',
    error: waiting.error,
    attempt: waiting.attempt,
    leftMs: Number.isNaN(at) ? 0 : Math.max(0, at - now),
  };
}

function elapsed(iso: string | undefined, now: number): number | null {
  if (!iso) return null;
  const then = Date.parse(iso);
  return Number.isNaN(then) ? null : Math.max(0, now - then);
}

/**
 * What a running review is doing, in words. `detail` adds what is known about the work: the size
 * of the diff, and how much of the model's reply has arrived.
 */
export function useStageWords(): (view: BitbucketReviewView, detail?: boolean) => string {
  const { t, i18n } = useTranslation('board');
  return (view, detail = false) => {
    const agent = view.source === 'agent';
    const reading = t(agent ? 'ready.agent.readingBranch' : 'ready.agent.readingDiff');
    if (!view.stage) return reading;
    const number = (value: number) => value.toLocaleString(i18n.language);
    const stats = detail && view.diffStats
      ? { files: number(view.diffStats.files), added: number(view.diffStats.added), removed: number(view.diffStats.removed) }
      : null;
    if (view.stage === 'model') {
      if (agent && view.reviewers) {
        const counted = { done: number(view.reviewers.done), total: number(view.reviewers.total) };
        // The user's team: its agents are the reviewers.
        return view.team?.name
          ? t('progress.now.teamReviewers', { ...counted, team: view.team.name })
          : t('progress.now.reviewers', counted);
      }
      if (agent) return stats ? t('progress.now.agentFiles', stats) : t('progress.now.agent');
      if (detail && typeof view.received === 'number' && view.received > 0) return t('progress.now.modelWriting', { received: number(view.received) });
      return stats ? t('progress.now.modelFiles', stats) : t('progress.now.model');
    }
    // A step a newer core names and this page does not know: the plain words stand in.
    return t(`progress.now.${view.stage}`, { defaultValue: reading });
  };
}

/** Where a pull request stands in the line, in words. */
function useQueueWords(): (view: BitbucketReviewView) => string {
  const { t } = useTranslation('board');
  return view => {
    if (view.position === 1) return t('progress.queued.next');
    if (typeof view.position === 'number' && view.position > 1) return t('progress.queued.position', { position: view.position });
    return t('progress.queued.unknown');
  };
}

/** A review is under way, waiting, or failed: something the page has to say beside the result. */
export function reviewNeedsWords(view: BitbucketReviewView | null | undefined): boolean {
  return view?.state === 'reviewing' || view?.state === 'queued' || view?.state === 'failed';
}

interface Props {
  view: BitbucketReviewView | null | undefined;
  /** `compact`: one line for a list row, made of spans (a row is a button). `full`: the panel and the tab. */
  variant: 'compact' | 'full';
  language: string;
  usual?: UsualDurations;
  /** The saved review is of an older commit than the branch is at. */
  stale?: boolean;
}

/**
 * Where one pull request's review stands, said so that a long review is visibly alive.
 *
 * Reviewing: the steps of this review in order (the done ones ticked, the current one alive, the
 * rest dim), what the current step is doing in words, and clocks that run. Queued: its place in
 * the line. Failed: the failure's own words. Done (a row only): when it was made and how long it
 * took. The clocks share one interval that exists only while something on screen needs it.
 */
export function ReviewProgress({ view, variant, language, usual, stale }: Props) {
  const { t } = useTranslation('board');
  const stageWords = useStageWords();
  const queueWords = useQueueWords();
  const state = view?.state;
  const now = useNow(state === 'reviewing' || state === 'queued');
  const compact = variant === 'compact';
  const Box = compact ? 'span' : 'div';
  const Line = compact ? 'span' : 'p';
  if (!view) return null;

  if (state === 'reviewing') {
    const steps = stepsOf(view.source);
    const at = view.stage ? steps.indexOf(view.stage) : -1;
    const total = elapsed(view.since, now);
    const onStep = elapsed(view.stageSince, now);
    const usually = usual?.[view.source ?? 'model'] ?? null;
    const expected = usually !== null && (total === null || total <= usually * NO_LONGER_USUAL)
      ? t('progress.usual', { duration: durationWords(rounded(usually), language) })
      : null;
    const nameOf = (stage: BitbucketReviewStage) => t(`progress.step.${stage === 'model' && view.source === 'agent' ? 'agent' : stage}`);
    const words = stageWords(view, true);
    // Whether the model is still sending is said in words and a clock, not by motion alone: with
    // reduced motion the step line stands still, and a running clock of the step proves nothing.
    // While it waits out a provider failure, nothing is expected from the model: the wait is said
    // instead of a silence.
    const wait = waitOf(view, now);
    const silence = wait ? null : silenceOf(view, now);
    const silent = silence !== null && silence.ms >= SILENT_AFTER_MS;
    const said = wait ? t('progress.waiting.said', { error: wait.error }) : undefined;
    if (compact) {
      return (
        <span className="board-progress" data-variant="compact" data-review-progress="reviewing" data-stage={view.stage}>
          {at >= 0 && (
            <>
              <span className="board-progress__track" aria-hidden="true">
                {steps.map((stage, index) => (
                  <span key={stage} className="board-progress__dot" data-step={index < at ? 'done' : index === at ? 'now' : 'next'} />
                ))}
              </span>
              <span className="sr-only">{t('progress.stepOf', { step: at + 1, total: steps.length })}</span>
            </>
          )}
          <span className="board-progress__words" title={words}>{words}</span>
          {wait && (
            <span className="board-progress__clock" data-clock="waiting" data-waiting={wait.kind} title={`${t(`progress.waiting.${wait.kind}`)} ${said}`}>
              {t('progress.waiting.short', { time: clock(wait.leftMs) })}
            </span>
          )}
          {silent && (
            <span className="board-progress__clock" data-clock="silent" data-silent="" title={t('progress.silentTitle', { time: clock(silence.ms) })}>
              {t('progress.silent', { time: clock(silence.ms) })}
            </span>
          )}
          {total !== null && <span className="board-progress__clock" data-clock="total" title={t('progress.clock.total', { time: clock(total) })}>{clock(total)}</span>}
        </span>
      );
    }
    return (
      <div className="board-progress" data-variant="full" data-review-progress="reviewing" data-stage={view.stage} role="group" aria-label={t('progress.label')}>
        {at >= 0 && (
          <ol className="board-progress__steps">
            {steps.map((stage, index) => {
              const step = index < at ? 'done' : index === at ? 'now' : 'next';
              return (
                <li key={stage} className="board-progress__step" data-step={step} data-stage={stage} aria-current={step === 'now' ? 'step' : undefined}>
                  <span className="board-progress__mark" aria-hidden="true">{step === 'done' && <CheckIcon />}</span>
                  <span className="board-progress__name">{nameOf(stage)}</span>
                  {step === 'done' && <span className="sr-only">{t('progress.done')}</span>}
                </li>
              );
            })}
          </ol>
        )}
        {/* A core that names no step: who reads what is said beside this (the agent's own line), so only the clock is. */}
        {view.stage && (
          <p className="board-progress__now">
            <span className="board-progress__words">{words}</span>
            {onStep !== null && <span className="board-progress__clock" data-clock="step" title={t('progress.clock.step', { time: clock(onStep) })}>{clock(onStep)}</span>}
          </p>
        )}
        {wait && (
          <p className="board-progress__waiting" data-waiting={wait.kind} title={said}>
            <ClockIcon className="board-progress__icon" aria-hidden="true" />
            <span className="board-progress__words">{t(`progress.waiting.${wait.kind}`)}</span>
            <span className="board-progress__clock" data-clock="retry">
              {wait.leftMs > 0
                ? t('progress.waiting.retryIn', { time: clock(wait.leftMs), attempt: wait.attempt })
                : t('progress.waiting.retryNow', { attempt: wait.attempt })}
            </span>
          </p>
        )}
        {silence !== null && (
          <p className="board-progress__heard" data-heard={silence.heard ? 'yes' : 'no'} data-silent={silent ? '' : undefined}>
            {silence.heard ? t('progress.heard', { time: clock(silence.ms) }) : t('progress.notHeard')}
          </p>
        )}
        {(total !== null || expected) && (
          <p className="board-progress__note">
            {total !== null && <span data-clock="total">{t('progress.clock.total', { time: clock(total) })}</span>}
            {total !== null && expected && ' '}
            {expected && <span data-usual="">{expected}</span>}
          </p>
        )}
      </div>
    );
  }

  if (state === 'queued') {
    const waited = elapsed(view.queuedAt, now);
    return (
      <Box className="board-progress" data-variant={variant} data-review-progress="queued">
        <ClockIcon className="board-progress__icon" aria-hidden="true" />
        <Line className="board-progress__words">{queueWords(view)}</Line>
        {waited !== null && <span className="board-progress__clock" data-clock="queued" title={t('progress.queued.waited', { time: clock(waited) })}>{clock(waited)}</span>}
      </Box>
    );
  }

  if (state === 'failed') {
    const error = view.error?.trim();
    return (
      <Box className="board-progress" data-variant={variant} data-review-progress="failed" data-tone="caution">
        <ExclamationTriangleIcon className="board-progress__icon" aria-hidden="true" />
        <Line className="board-progress__error" title={compact ? error : undefined}>
          {error ? t(compact ? 'progress.failed.words' : 'progress.failed.reason', { error }) : t('progress.failed.unknown')}
        </Line>
        {compact && <span className="board-progress__hint">{t('progress.failed.again')}</span>}
      </Box>
    );
  }

  // A finished review: only a row says it here; the panel and the tab have their own places for it.
  const review = view.review;
  if (!compact || !review?.reviewedAt) return null;
  const when = ago(review.reviewedAt, language);
  const took = typeof review.durationMs === 'number' && review.durationMs > 0 ? durationWords(review.durationMs, language) : null;
  return (
    <span className="board-progress" data-variant="compact" data-review-progress="done">
      <span className="board-progress__words" title={new Date(review.reviewedAt).toLocaleString(language)}>
        {stale
          ? t('progress.reviewedStale', { when })
          : took ? t('progress.reviewedIn', { when, duration: took }) : t('progress.reviewed', { when })}
      </span>
    </span>
  );
}

/** "Reviewed 2 minutes ago, in 38 sec": when a saved review was made and how long it took. */
export function useReviewedWords(): (reviewedAt: string | undefined, durationMs: number | undefined, language: string) => string {
  const { t } = useTranslation('board');
  return (reviewedAt, durationMs, language) => {
    if (!reviewedAt) return '';
    const when = ago(reviewedAt, language);
    return typeof durationMs === 'number' && durationMs > 0
      ? t('progress.reviewedIn', { when, duration: durationWords(durationMs, language) })
      : t('progress.reviewed', { when });
  };
}

/** The clock of a running review since it began, for a place that draws its own unit (the crew). */
export function useReviewClock(view: BitbucketReviewView | null | undefined): string | null {
  const now = useNow(view?.state === 'reviewing');
  const total = view?.state === 'reviewing' ? elapsed(view.since, now) : null;
  return total === null ? null : clock(total);
}
