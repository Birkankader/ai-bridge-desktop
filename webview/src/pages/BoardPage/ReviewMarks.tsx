import type { ReactNode } from 'react';
import { ArrowLongRightIcon } from '@heroicons/react/24/outline';
import { AgentMark, TeamMark } from '@/components/Identity';
import { IDENTITY_TILE_CLASS } from '@/components/Identity/identityLook';
import { IDENTITY_COLORS, isIdentityColor, isIdentityIcon } from '@/shared';
import { useTranslation } from '@/i18n';
import type { BitbucketParticipant, BitbucketReviewRecord, BitbucketReviewTeam, BitbucketReviewView } from '@/shared';
import type { Tone } from './readiness';

/** The initials a person is drawn with: the first letters of the first and last word of the name. */
export function initialsOf(name: string): string {
  const words = name.trim().split(/[\s._-]+/).filter(Boolean);
  if (words.length === 0) return '?';
  const first = Array.from(words[0])[0] ?? '';
  const last = words.length > 1 ? Array.from(words[words.length - 1])[0] ?? '' : '';
  return (first + last).toLocaleUpperCase();
}

/** One of the eight identity colours, always the same for the same name. */
function colourOf(name: string) {
  let sum = 0;
  for (const letter of name) sum = (sum * 31 + (letter.codePointAt(0) ?? 0)) % 9973;
  return IDENTITY_COLORS[sum % IDENTITY_COLORS.length];
}

/**
 * A person as their initials on a tile of their own colour. Bitbucket's and Jira's pictures need
 * the token, so the page never asks for them. The name is the tile's title and its label, or
 * `label` when the caller can say who the person is here ("Assignee: Jane Doe").
 */
export function Avatar({ name, status, size = 22, label = name }: { name: string; status?: BitbucketParticipant['status']; size?: number; label?: string }) {
  return (
    <span
      role="img"
      aria-label={label}
      title={label}
      data-status={status}
      className={`board-avatar ${IDENTITY_TILE_CLASS[colourOf(name)]}`}
      style={{ width: size, height: size, fontSize: Math.round(size * 0.42) }}
    >
      {initialsOf(name)}
    </span>
  );
}

/**
 * The agent's number as a ring that fills to it. Without a number the ring is empty; `working`
 * circles it with the travelling arc (the agent is reading), `waiting` with a still one. `partial`
 * is a review that read the diff alone.
 */
export function ScoreRing({ score, tone, size = 'md', working, waiting, partial, title, label, children }: {
  score?: number | null;
  tone: Tone | 'closed';
  /** `xl` is the Ledger page's ring beside the title, its number set by the stylesheet. */
  size?: 'sm' | 'md' | 'lg' | 'xl';
  working?: boolean;
  waiting?: boolean;
  /** The review read the diff alone: the ring is drawn dashed. */
  partial?: boolean;
  /** The ring's tooltip. */
  title?: string;
  /** What the ring says to a screen reader. Left out, the ring is decoration. */
  label?: string;
  /** Drawn in the middle instead of the number (the agent's mark while it reads). */
  children?: ReactNode;
}) {
  const box = size === 'xl' ? 104 : size === 'lg' ? 64 : size === 'md' ? 40 : 30;
  const stroke = size === 'xl' ? 1.05 : size === 'lg' ? 3.2 : 3.6;
  const known = typeof score === 'number';
  const a11y = label ? { role: 'img', 'aria-label': label } : { 'aria-hidden': true as const };
  return (
    <span
      {...a11y}
      title={title}
      data-tone={tone}
      data-size={size}
      data-score={known ? score : undefined}
      data-waiting={waiting && !working ? '' : undefined}
      data-partial={partial ? '' : undefined}
      className={`board-ring ${working || waiting ? 'board-orbit' : ''}`}
      style={{ width: box, height: box, borderRadius: 999 }}
    >
      {/* r = 15.9155 makes the circle's length 100, so the dash is the number itself. */}
      <svg viewBox="0 0 36 36" width={box} height={box}>
        <circle className="board-ring__track" cx="18" cy="18" r="15.9155" strokeWidth={stroke} />
        {known && <circle className="board-ring__value" cx="18" cy="18" r="15.9155" strokeWidth={stroke} strokeDasharray={`${Math.max(0, Math.min(100, score))} 100`} />}
      </svg>
      <span className="board-ring__number" style={size === 'xl' ? undefined : { fontSize: size === 'lg' ? 20 : size === 'md' ? 13 : 11 }}>
        {children ?? (known ? <span>{score}{size === 'lg' && <small>%</small>}</span> : <span className="text-text-tertiary">–</span>)}
      </span>
    </span>
  );
}

/** Whether a review read the diff alone: the model without a checkout of the branch. */
export function readDiffAlone(review?: Pick<BitbucketReviewRecord, 'source'> | null): boolean {
  return review?.source === 'model';
}

/** A branch and where it goes, as two pills with an arrow that mirrors in right-to-left. */
export function BranchPair({ from, to }: { from?: string; to?: string }) {
  return (
    <span className="inline-flex min-w-0 items-center gap-1 text-caption">
      <span className="board-branch"><span>{from}</span></span>
      <ArrowLongRightIcon width={14} height={14} className="shrink-0 text-text-tertiary rtl:-scale-x-100" aria-hidden="true" />
      <span className="board-branch"><span>{to}</span></span>
    </span>
  );
}

/** How long ago, in the user's language: "3 minutes ago". */
export function ago(iso: string | number | undefined, language: string, now = Date.now()): string {
  if (iso === undefined) return '';
  const then = typeof iso === 'number' ? iso : Date.parse(iso);
  if (Number.isNaN(then)) return '';
  const seconds = Math.round((then - now) / 1000);
  const format = new Intl.RelativeTimeFormat(language, { numeric: 'auto' });
  const steps: Array<[Intl.RelativeTimeFormatUnit, number]> = [['year', 31_536_000], ['month', 2_592_000], ['day', 86_400], ['hour', 3600], ['minute', 60]];
  for (const [unit, size] of steps) {
    if (Math.abs(seconds) >= size) return format.format(Math.round(seconds / size), unit);
  }
  return format.format(Math.min(0, seconds), 'second');
}

/**
 * The user's team a review was asked of: the running or waiting review's own (none for the default
 * review), otherwise the saved review's. Null when no team was asked.
 */
export function reviewTeamOf(view: BitbucketReviewView | null | undefined): BitbucketReviewTeam | null {
  if (!view) return null;
  return view.state === 'reviewing' || view.state === 'queued' ? view.team ?? null : view.review?.team ?? null;
}

/**
 * The name the reviewer goes by: the user's team the review was asked of ("Team Backend"), else its
 * agent file's, or "the model" when no agent's instructions were followed.
 */
export function useReviewerName(view: BitbucketReviewView | null | undefined): string {
  const { t } = useTranslation('board');
  const team = reviewTeamOf(view);
  if (team?.name) return t('ready.reviewer.team', { team: team.name });
  const agent = view?.state === 'reviewing' || view?.state === 'queued' ? view.agent ?? view.review?.agent : view?.review?.agent ?? view?.agent;
  return agent || t('ready.reviewer.model');
}

/**
 * Who reviews, as a mark: the team's (round) when the user's team was asked, else the agent's
 * (square). Decoration beside the name, which the caller always draws too.
 */
export function ReviewerMark({ view, size = 'md' }: { view: BitbucketReviewView | null | undefined; size?: 'sm' | 'md' }) {
  const team = reviewTeamOf(view);
  if (team) {
    return (
      <TeamMark
        id={team.id}
        color={isIdentityColor(team.color) ? team.color : null}
        icon={isIdentityIcon(team.icon) ? team.icon : null}
        size={size}
      />
    );
  }
  const agent = view?.state === 'reviewing' || view?.state === 'queued' ? view.agent ?? view.review?.agent ?? null : view?.review?.agent ?? view?.agent ?? null;
  return <AgentMark name={agent} size={size} />;
}

/**
 * Which of a team review's source texts says how its auditor went: it checked the findings (the
 * plain text), it could not finish (`Unaudited`), or none ran because no reviewer found anything
 * an auditor checks (`Clean`: the record has no `audited`).
 */
function auditWord(audited: boolean | undefined): '' | 'Unaudited' | 'Clean' {
  if (audited === false) return 'Unaudited';
  return audited === undefined ? 'Clean' : '';
}

/**
 * How a saved review read the change, in words: the agent in a checkout of the branch, the user's
 * team, or the diff alone; when the agent or the team could not review and the diff was read
 * instead, why; whether the auditor was stopped before it was done; and which models were asked.
 */
export function useSourceWords(): (review: Pick<BitbucketReviewRecord, 'source' | 'fallback' | 'reviewers' | 'audited' | 'auditCutShort' | 'models' | 'team'>) => string {
  const { t } = useTranslation('board');
  const read = (review: Pick<BitbucketReviewRecord, 'source' | 'fallback' | 'reviewers' | 'audited' | 'team'>) => {
    const team = review.team;
    const leftOut = team?.unavailable?.length ? ` ${t('review.source.teamLeftOut', { agents: team.unavailable.join(', ') })}` : '';
    if (review.fallback) {
      return team
        ? t('review.source.teamFallback', { team: team.name, reason: review.fallback })
        : t('review.source.fallback', { reason: review.fallback });
    }
    // A review of the user's team names it and its agents, and whether the auditor checked them.
    if (team && review.source === 'agent') {
      const words = t(`review.source.teamOf${auditWord(review.audited)}`, {
        team: team.name,
        agents: team.agents.join(', '),
        count: team.agents.length,
      });
      return `${words}${leftOut}`;
    }
    // A review of the agent's team says how many read it and whether the auditor checked them.
    if (review.source === 'agent' && typeof review.reviewers === 'number' && review.reviewers > 0) {
      return t(`review.source.team${auditWord(review.audited)}`, { reviewers: review.reviewers });
    }
    return t(`review.source.${review.source}`, { defaultValue: '' });
  };
  return review => [
    read(review),
    ...(review.auditCutShort && review.audited !== false ? [t('ready.caveat.auditCut')] : []),
    ...(review.models?.length ? [t('review.source.models', { count: review.models.length, models: review.models.join(', ') })] : []),
  ].filter(Boolean).join(' ');
}

/**
 * Who reviews this pull request and what they are doing now: the agent's mark (circled by the
 * travelling arc while it reads), its name, and one line of status. The name is always drawn:
 * the mark is never the only signal. `status` replaces the line when the caller knows more (how
 * long a finished review took).
 */
export function AgentPresence({ view, language, size = 'md', status: said }: {
  view: BitbucketReviewView | null | undefined; language: string; size?: 'sm' | 'md'; status?: string | null;
}) {
  const { t } = useTranslation('board');
  const name = useReviewerName(view);
  const team = reviewTeamOf(view);
  const working = view?.state === 'reviewing';
  const waiting = view?.state === 'queued';
  const status = said || (working
    // With the steps known, the step line beside it says what the review is at; this says only that it works.
    ? t(view?.stage ? 'ready.agent.working' : view?.source === 'agent' ? 'ready.agent.readingBranch' : 'ready.agent.readingDiff')
    : waiting
      ? t('ready.agent.queued')
      : view?.state === 'failed'
        ? t('ready.agent.failed')
        : view?.review?.reviewedAt
          ? t('ready.agent.reviewed', { when: ago(view.review.reviewedAt, language) })
          : t('ready.agent.idle'));
  return (
    <span className="inline-flex min-w-0 items-center gap-2.5" data-agent-presence={view?.state ?? 'none'} data-review-team={team?.id}>
      {/* An agent's tile is square and a team's is round, so the arc follows its shape. */}
      <span
        className={working || waiting ? 'board-orbit inline-grid' : 'inline-grid'}
        data-waiting={waiting ? '' : undefined}
        style={{ ['--orbit-radius' as string]: team ? '999px' : size === 'md' ? '11px' : '9px' }}
      >
        <ReviewerMark view={view} size={size} />
      </span>
      <span className="min-w-0 leading-tight">
        <span className="board-agent__name block truncate text-body text-text-primary">{name}</span>
        <span
          className="board-agent__status block truncate text-caption text-text-secondary"
          data-working={working ? '' : undefined}
          title={view?.state === 'failed' ? view.error : undefined}
        >
          {status}
        </span>
      </span>
    </span>
  );
}
