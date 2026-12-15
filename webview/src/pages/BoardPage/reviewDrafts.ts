import { useSyncExternalStore } from 'react';
import type { BitbucketReviewDraft, BitbucketReviewRecord, BitbucketReviewTeam } from '@/shared';
import type { PullRequestRef } from './useWork';

/**
 * A review's drafts as the window edits them: the text the user changed, which ones are ticked,
 * which were posted. They start from the review the core saved (`atlassian-reviews.json`), so
 * closing the app does not lose them; what is typed into a draft here lives in the window until
 * it is posted. Nothing here is on Bitbucket until the user posts a draft, and a posted draft is
 * marked, not removed. A draft somebody already said on the pull request (`said`) is a finding
 * that is never ticked or posted.
 */
export interface Draft extends Omit<BitbucketReviewDraft, 'id' | 'posted'> {
  /** The window's own number for the draft. */
  id: number;
  /** Its number in the saved review; a review that was never saved gives none. */
  draftId?: number;
  selected: boolean;
  posted: boolean;
  error?: string;
  /** The user changed its text in this window. */
  edited?: boolean;
  /**
   * The user discarded it and can still take it back: its row says so in place. It leaves the
   * window, and the saved review, when the tab closes ([`takeDiscarded`]).
   */
  discarded?: boolean;
}

export interface Review {
  source: BitbucketReviewRecord['source'];
  agent?: string | null;
  /** Why the agent could not review and the diff was read instead; absent when it did not fall back. */
  fallback?: string | null;
  /** How many of the agent's reviewers read it; absent for a review of the diff. */
  reviewers?: number;
  /** Whether the auditor checked the reviewers' findings (false: merged unchecked). */
  audited?: boolean;
  /** The user's team the review was asked of; absent for the default review. */
  team?: BitbucketReviewTeam | null;
  summary: string;
  score?: number;
  verdict?: BitbucketReviewRecord['verdict'];
  counts?: BitbucketReviewRecord['counts'];
  reviewedAt?: string;
  /** How long the review took, in milliseconds. */
  durationMs?: number;
  drafts: Draft[];
}

const reviews = new Map<string, Review>();
/** The saved reviews this window already took its drafts from, by key and time: taken once each. */
const seeded = new Set<string>();
const listeners = new Set<() => void>();
let nextId = 1;

function keyOf(ref: PullRequestRef): string {
  return `${ref.projectKey}/${ref.slug}/${ref.id}`;
}

function changed() {
  for (const listener of listeners) listener();
}

function fromRecord(record: BitbucketReviewRecord): Review {
  return {
    source: record.source,
    agent: record.agent,
    fallback: record.fallback,
    reviewers: record.reviewers,
    audited: record.audited,
    team: record.team,
    summary: record.summary,
    score: record.score,
    verdict: record.verdict,
    counts: record.counts,
    reviewedAt: record.reviewedAt,
    durationMs: record.durationMs,
    // Every draft starts not chosen: posting is the user's choice, draft by draft.
    drafts: (record.drafts ?? []).map(({ id, posted, ...draft }) => ({
      ...draft, id: nextId++, draftId: id, selected: false, posted: Boolean(posted),
    })),
  };
}

/** A review the user just asked for: it replaces what the window had. */
export function setReview(ref: PullRequestRef, record: BitbucketReviewRecord): void {
  const key = keyOf(ref);
  if (record.reviewedAt) seeded.add(`${key}@${record.reviewedAt}`);
  reviews.set(key, fromRecord(record));
  changed();
}

/**
 * The review the core has saved, taken once: a newer saved review replaces the window's drafts,
 * the same one never does (the user's edits and discards in this window stand). The same review
 * saved again brings only its marks: a draft posted, or found already said, since.
 */
export function seedReview(ref: PullRequestRef, record: BitbucketReviewRecord | null | undefined): void {
  if (!record?.reviewedAt) return;
  const key = keyOf(ref);
  const mark = `${key}@${record.reviewedAt}`;
  if (seeded.has(mark)) {
    takeMarks(ref, record);
    return;
  }
  seeded.add(mark);
  reviews.set(key, fromRecord(record));
  changed();
}

/**
 * The marks of the saved review on the window's drafts of it: posted, or already said by
 * somebody (which unticks it). The answer is how many drafts the window had ticked that the core
 * found already said.
 */
export function takeMarks(ref: PullRequestRef, record: BitbucketReviewRecord | null | undefined): number {
  const key = keyOf(ref);
  const review = reviews.get(key);
  if (!review || !record?.drafts?.length || (record.reviewedAt && review.reviewedAt !== record.reviewedAt)) return 0;
  const byId = new Map(record.drafts.flatMap(draft => (draft.id === undefined ? [] : [[draft.id, draft] as const])));
  let touched = false;
  let unticked = 0;
  const drafts = review.drafts.map(draft => {
    const saved = draft.draftId === undefined ? undefined : byId.get(draft.draftId);
    if (!saved) return draft;
    const said = !draft.said && saved.said ? saved.said : undefined;
    const posted = !draft.posted && saved.posted === true;
    if (!said && !posted) return draft;
    touched = true;
    if (said && draft.selected) unticked += 1;
    return { ...draft, ...(said ? { said } : {}), ...(posted ? { posted: true } : {}), selected: false };
  });
  if (touched) {
    reviews.set(key, { ...review, drafts });
    changed();
  }
  return unticked;
}

/** The window's review of a pull request now, outside a render. */
export function currentReview(ref: PullRequestRef): Review | null {
  return reviews.get(keyOf(ref)) ?? null;
}

export function updateDraft(ref: PullRequestRef, id: number, patch: Partial<Draft>): void {
  const review = reviews.get(keyOf(ref));
  if (!review) return;
  reviews.set(keyOf(ref), { ...review, drafts: review.drafts.map(draft => (draft.id === id ? { ...draft, ...patch } : draft)) });
  changed();
}

/** Ticks or unticks several drafts at once; a posted, already said or discarded one is never ticked. */
export function chooseDrafts(ref: PullRequestRef, ids: readonly number[], selected: boolean): void {
  const review = reviews.get(keyOf(ref));
  if (!review) return;
  const chosen = new Set(ids);
  reviews.set(keyOf(ref), {
    ...review,
    drafts: review.drafts.map(draft => (chosen.has(draft.id) ? { ...draft, selected: selected && !draft.posted && !draft.said && !draft.discarded } : draft)),
  });
  changed();
}

/** Discarded, for now: the row offers to take it back until the tab closes. */
export function discardDraft(ref: PullRequestRef, id: number): void {
  updateDraft(ref, id, { discarded: true, selected: false });
}

export function restoreDraft(ref: PullRequestRef, id: number): void {
  updateDraft(ref, id, { discarded: false });
}

/**
 * The discarded drafts leave the window for good: their numbers in the saved review, for the core
 * to remove there too.
 */
export function takeDiscarded(ref: PullRequestRef): number[] {
  const review = reviews.get(keyOf(ref));
  if (!review?.drafts.some(draft => draft.discarded)) return [];
  const gone = review.drafts.filter(draft => draft.discarded);
  reviews.set(keyOf(ref), { ...review, drafts: review.drafts.filter(draft => !draft.discarded) });
  changed();
  return gone.flatMap(draft => (draft.draftId === undefined ? [] : [draft.draftId]));
}

export function removeDraft(ref: PullRequestRef, id: number): void {
  const review = reviews.get(keyOf(ref));
  if (!review) return;
  reviews.set(keyOf(ref), { ...review, drafts: review.drafts.filter(draft => draft.id !== id) });
  changed();
}

export function clearReview(ref: PullRequestRef): void {
  reviews.delete(keyOf(ref));
  changed();
}

export function useReview(ref: PullRequestRef): Review | null {
  const key = keyOf(ref);
  return useSyncExternalStore(
    listener => { listeners.add(listener); return () => { listeners.delete(listener); }; },
    () => reviews.get(key) ?? null,
  );
}

/** For tests. */
export function resetReviews(): void {
  reviews.clear();
  seeded.clear();
  changed();
}
