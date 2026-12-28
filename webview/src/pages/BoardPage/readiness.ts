import type {
  BitbucketBuildCounts,
  BitbucketBuildStatus,
  BitbucketMergeCheck,
  BitbucketParticipant,
  BitbucketPullRequest,
  BitbucketReviewRecord,
  BitbucketReviewView,
} from '@/shared';

/**
 * How ready a pull request is to merge, read from four sources that are never mixed up:
 * Bitbucket's own merge check (conflicts, the repository's merge checks), the builds the build
 * servers reported to Bitbucket for the branch's latest commit, the reviewers' verdicts on
 * Bitbucket, and the app's review (the agent's score). Each is one gate on the way from the branch
 * to its target; the page draws them in this order.
 */
export type Tone = 'ready' | 'caution' | 'blocked' | 'pending';
export type GateId = 'conflicts' | 'checks' | 'builds' | 'reviewers' | 'agent';

export interface Gate {
  id: GateId;
  tone: Tone;
  /** A key under `ready.gate.<id>` and what it is filled with. */
  text: string;
  values?: Record<string, string | number>;
  /** Bitbucket's own words (a veto), shown as they came. */
  details?: string[];
  /** The agent is reading now. */
  working?: boolean;
}

export interface Readiness {
  /** `closed` is a pull request that is merged or declined: nothing is left to judge. */
  tone: Tone | 'closed';
  /** A key under `ready.headline`. */
  headline: string;
  gates: Gate[];
  /** The first gate that stands in the way, for the line under the headline. */
  blocker: Gate | null;
}

export function reviewKey(ref: { projectKey: string; slug: string; id: number }): string {
  return `${ref.projectKey}/${ref.slug}/${ref.id}`;
}

/** The review is of the commit the branch is at now. Unknown commits count as current. */
export function reviewIsCurrent(pullRequest: BitbucketPullRequest, view: BitbucketReviewView | null | undefined): boolean {
  const reviewed = view?.review?.commit;
  const head = pullRequest.fromRef?.latestCommit;
  return !reviewed || !head || reviewed === head;
}

/**
 * The builds to judge by: what Bitbucket answers now, else what it said when the saved review of
 * this very commit ended. That there were none then does not say that there are none now, and one
 * that ran then has most likely ended: only a failed one is still held against the merge.
 */
export function buildsOf<T>(now: T | null | undefined, pullRequest: BitbucketPullRequest, view: BitbucketReviewView | null | undefined): T | BitbucketBuildStatus[] | null {
  const saved = (reviewIsCurrent(pullRequest, view) ? view?.review?.builds?.values : null) ?? [];
  const holds = saved.some(isFailedBuild) || (saved.length > 0 && !saved.some(build => build.state === 'INPROGRESS'));
  return now ?? (holds ? saved : null);
}

function conflictsGate(merge: BitbucketMergeCheck | null | undefined): Gate {
  if (!merge) return { id: 'conflicts', tone: 'pending', text: 'unknown' };
  return merge.conflicted
    ? { id: 'conflicts', tone: 'blocked', text: 'conflicted' }
    : { id: 'conflicts', tone: 'ready', text: 'clean' };
}

/**
 * Words of a merge check that waits for reviewers to approve ("Requires approvals", "You still
 * need 2 approvals…", "Not all required reviewers have approved yet"), in the languages Bitbucket
 * Data Center ships. Bitbucket gives a veto no id, only words, so a check this does not recognise
 * keeps blocking: the safe side.
 */
const APPROVALS = /approv|genehmig|freigabe|approb|aprob|aprova|одобр|утвержд|承認|批准|审批|승인/i;

/** A merge check that only waits for approvals: what reviewing is for, not a fault of the change. */
export function isApprovalVeto(veto: { summaryMessage?: string; detailedMessage?: string }): boolean {
  return APPROVALS.test(`${veto.summaryMessage ?? ''}\n${veto.detailedMessage ?? ''}`);
}

function checksGate(merge: BitbucketMergeCheck | null | undefined): Gate {
  if (!merge) return { id: 'checks', tone: 'pending', text: 'unknown' };
  const said = (merge.vetoes ?? []).filter(veto => veto.summaryMessage || veto.detailedMessage);
  const vetoes = said.map(veto => veto.summaryMessage || veto.detailedMessage || '');
  // Every check that fails only waits for approvals: the gate waits, as reviewers who have not
  // answered do. The pull request is not mergeable yet, and nothing in it has to change.
  if (said.length > 0 && said.every(isApprovalVeto)) {
    return { id: 'checks', tone: 'pending', text: 'approvals', values: { count: vetoes.length }, details: vetoes };
  }
  if (vetoes.length > 0) return { id: 'checks', tone: 'blocked', text: 'vetoed', values: { count: vetoes.length }, details: vetoes };
  // Bitbucket says no and names neither a conflict nor a check: said as it is.
  if (merge.canMerge === false && !merge.conflicted) return { id: 'checks', tone: 'blocked', text: 'refused' };
  return { id: 'checks', tone: 'ready', text: 'passed' };
}

/** A build that failed, by Bitbucket's word for it. */
export function isFailedBuild(build: BitbucketBuildStatus): boolean {
  return build.state === 'FAILED';
}

/** The builds of a commit: each of them (a pull request's page), or their numbers (a list row). */
export type Builds = BitbucketBuildStatus[] | BitbucketBuildCounts;

/**
 * The builds of the branch's latest commit. `null` or `undefined` is not known: that does not hold
 * the merge back, as a repository with no build server does not, but it is said beside a pull
 * request that looks ready. A failed build blocks, a running one keeps the pull request waiting.
 */
function buildsGate(builds: Builds | null | undefined): Gate {
  if (!builds) return { id: 'builds', tone: 'pending', text: 'unknown' };
  const each = Array.isArray(builds) ? builds : null;
  const counts: BitbucketBuildCounts = Array.isArray(builds) ? {
    failed: builds.filter(isFailedBuild).length,
    inProgress: builds.filter(build => build.state === 'INPROGRESS').length,
    successful: builds.filter(build => build.state === 'SUCCESSFUL').length,
  } : builds;
  // Every kind of build the server counted, also one that has no name here.
  const total = each?.length ?? Object.values(counts).reduce<number>((sum, count) => sum + (typeof count === 'number' ? count : 0), 0);
  if (total === 0) return { id: 'builds', tone: 'pending', text: 'none' };
  const failed = counts.failed ?? 0;
  if (failed > 0) {
    return {
      id: 'builds', tone: 'blocked', text: 'failed', values: { count: failed, total },
      ...(each && { details: each.filter(isFailedBuild).map(build => build.name || build.key || '') }),
    };
  }
  const running = counts.inProgress ?? 0;
  if (running > 0) return { id: 'builds', tone: 'pending', text: 'running', values: { count: running, total } };
  const passed = counts.successful ?? 0;
  // A word Bitbucket did not have when this was written: said as unknown, never as passed.
  if (passed < total) return { id: 'builds', tone: 'pending', text: 'other', values: { passed, total } };
  return { id: 'builds', tone: 'ready', text: 'passed', values: { count: total } };
}

/** A builds gate that only says nothing is known: it holds nothing up and waits for nothing. */
function buildsSayNothing(gate: Gate): boolean {
  return gate.id === 'builds' && (gate.text === 'unknown' || gate.text === 'none');
}

function reviewersGate(reviewers: BitbucketParticipant[]): Gate {
  const total = reviewers.length;
  if (total === 0) return { id: 'reviewers', tone: 'pending', text: 'none' };
  const approved = reviewers.filter(each => each.status === 'APPROVED').length;
  const needsWork = reviewers.filter(each => each.status === 'NEEDS_WORK').length;
  if (needsWork > 0) return { id: 'reviewers', tone: 'caution', text: 'needsWork', values: { count: needsWork } };
  if (approved === 0) return { id: 'reviewers', tone: 'pending', text: 'waiting', values: { total } };
  return { id: 'reviewers', tone: 'ready', text: 'approved', values: { approved, total } };
}

/**
 * The risks a review found. One or two without a bug leave its verdict at `ready` (they do not ask
 * for changes), so whoever says `ready` says them too.
 */
export function openRisks(review: Pick<BitbucketReviewRecord, 'counts'> | null | undefined): number {
  return review?.counts?.risk ?? 0;
}

/** One thing that makes a review say less than its verdict sounds: a key under `ready.caveat`. */
export interface ReviewCaveat {
  id: 'partial' | 'unaudited' | 'auditCut' | 'unread' | 'unreadPart' | 'carried';
  count?: number;
  /** The files it is about, by path. */
  files?: string[];
}

/**
 * What a review did not do, whatever it found: it read the diff alone, its findings were not
 * checked (to the end), part of the change may not have been read, or findings of the review before
 * it are in it unchecked. The core says the same in its notification.
 */
export function reviewCaveats(review: Partial<BitbucketReviewRecord> | null | undefined): ReviewCaveat[] {
  if (!review) return [];
  const caveats: ReviewCaveat[] = [];
  if (review.source === 'model') caveats.push({ id: 'partial' });
  if (review.audited === false) caveats.push({ id: 'unaudited' });
  else if (review.auditCutShort) caveats.push({ id: 'auditCut' });
  const unread = review.unread;
  if (unread) {
    const files = unread.files ?? [];
    caveats.push(typeof unread.count === 'number' ? { id: 'unread', count: unread.count, files } : { id: 'unreadPart', files });
  }
  const carried = (review.drafts ?? []).filter(draft => draft.carriedOver).length;
  if (carried > 0) caveats.push({ id: 'carried', count: carried });
  return caveats;
}

function agentGate(pullRequest: BitbucketPullRequest, view: BitbucketReviewView | null | undefined): Gate {
  if (view?.state === 'reviewing') return { id: 'agent', tone: 'pending', text: 'reviewing', working: true };
  if (view?.state === 'queued') return { id: 'agent', tone: 'pending', text: 'queued', working: true };
  const review = view?.review;
  if (!review || review.score === undefined) {
    return { id: 'agent', tone: 'pending', text: view?.state === 'failed' ? 'failed' : 'none' };
  }
  if (!reviewIsCurrent(pullRequest, view)) return { id: 'agent', tone: 'pending', text: 'stale', values: { score: review.score } };
  const tone: Tone = review.verdict === 'ready' ? 'ready' : review.verdict === 'blocked' ? 'blocked' : 'caution';
  // Nothing found is worth what was looked at: a review that did not look at all of it is no yes.
  if (tone === 'ready' && reviewCaveats(review).length > 0) return { id: 'agent', tone: 'caution', text: 'incomplete', values: { score: review.score } };
  const risks = openRisks(review);
  if (tone === 'ready' && risks > 0) return { id: 'agent', tone, text: 'risks', values: { score: review.score, count: risks } };
  return { id: 'agent', tone, text: review.verdict ?? 'changes', values: { score: review.score } };
}

/** Nobody could say how the builds went: that holds nothing up, and is said beside a "ready". */
export function buildsUnknown(readiness: Readiness): boolean {
  return readiness.gates.some(gate => gate.id === 'builds' && gate.text === 'unknown');
}

/**
 * The gate whose detail the panel opens by itself: the first one that blocks or cautions, so the
 * reason is on the screen without a click. A gate that found nothing, or still waits, stays closed,
 * and so does every gate of a pull request that is merged or declined.
 */
export function gateToOpen(readiness: Readiness): GateId | null {
  if (readiness.tone === 'closed') return null;
  return readiness.gates.find(gate => gate.tone === 'blocked' || gate.tone === 'caution')?.id ?? null;
}

/**
 * The gates of one pull request and what they add up to. `merge` is Bitbucket's merge check when
 * the page has a fresh one; a list row passes the one saved with the review. `builds` are the
 * builds of the branch's latest commit.
 */
export function readinessOf(input: {
  pullRequest: BitbucketPullRequest;
  merge?: BitbucketMergeCheck | null;
  builds?: Builds | null;
  review?: BitbucketReviewView | null;
}): Readiness {
  const { pullRequest, review } = input;
  const merge = input.merge ?? null;
  const gates = [
    conflictsGate(merge),
    checksGate(merge),
    buildsGate(input.builds),
    reviewersGate(pullRequest.reviewers ?? []),
    agentGate(pullRequest, review),
  ];
  if (pullRequest.state === 'MERGED' || pullRequest.state === 'DECLINED') {
    return { tone: 'closed', headline: pullRequest.state === 'MERGED' ? 'merged' : 'declined', gates, blocker: null };
  }
  const blocked = gates.find(gate => gate.tone === 'blocked') ?? null;
  if (blocked) return { tone: 'blocked', headline: 'blocked', gates, blocker: blocked };
  const caution = gates.find(gate => gate.tone === 'caution') ?? null;
  const [conflicts, checks, builds, , agent] = gates;
  if (caution) {
    // "Can merge" is Bitbucket's to say: until its merge check has, the headline is what it waits for.
    const clear = conflicts.tone === 'ready' && checks.tone === 'ready';
    const headline = clear ? 'caution' : checks.text === 'approvals' ? 'approvals' : 'pending';
    return { tone: 'caution', headline, gates, blocker: caution };
  }
  // Ready means every source that can say no has said yes. Reviewers who have not answered do
  // not hold it back: when the repository requires approvals, Bitbucket says so as a merge check.
  // Builds that are not known, or that no build server reported, do not either.
  const buildsDone = builds.tone === 'ready' || buildsSayNothing(builds);
  if (conflicts.tone === 'ready' && checks.tone === 'ready' && buildsDone && agent.tone === 'ready') {
    return { tone: 'ready', headline: 'ready', gates, blocker: null };
  }
  // While the agent reads, that is what the panel says first: nothing Bitbucket waits for holds
  // the review up. Otherwise the first gate still out, and approvals by their own name.
  const waiting = agent.working
    ? agent
    : gates.find(gate => gate.tone === 'pending' && gate.id !== 'reviewers' && !buildsSayNothing(gate)) ?? null;
  const headline = agent.working
    ? agent.text
    : waiting === checks && checks.text === 'approvals' ? 'approvals' : 'pending';
  return { tone: 'pending', headline, gates, blocker: waiting };
}
