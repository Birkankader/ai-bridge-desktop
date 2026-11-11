import { useSyncExternalStore } from 'react';
import type { BitbucketReviewAnswer, BitbucketReviewDraft } from '@/shared';
import type { PullRequestRef } from './useWork';

/**
 * A review's drafts, kept by the window while it is open so that closing a pull request and
 * opening it again does not lose them. They are the app's own: nothing here is on Bitbucket until
 * the user posts a draft, and a posted draft is marked, not removed.
 */
export interface Draft extends BitbucketReviewDraft {
  id: number;
  selected: boolean;
  posted: boolean;
  error?: string;
}

export interface Review {
  source: BitbucketReviewAnswer['source'];
  summary: string;
  drafts: Draft[];
}

const reviews = new Map<string, Review>();
const listeners = new Set<() => void>();
let nextId = 1;

function keyOf(ref: PullRequestRef): string {
  return `${ref.projectKey}/${ref.slug}/${ref.id}`;
}

function changed() {
  for (const listener of listeners) listener();
}

export function setReview(ref: PullRequestRef, answer: BitbucketReviewAnswer): void {
  reviews.set(keyOf(ref), {
    source: answer.source,
    summary: answer.summary,
    // Every draft starts not chosen: posting is the user's choice, draft by draft.
    drafts: answer.drafts.map(draft => ({ ...draft, id: nextId++, selected: false, posted: false })),
  });
  changed();
}

export function updateDraft(ref: PullRequestRef, id: number, patch: Partial<Draft>): void {
  const review = reviews.get(keyOf(ref));
  if (!review) return;
  reviews.set(keyOf(ref), { ...review, drafts: review.drafts.map(draft => (draft.id === id ? { ...draft, ...patch } : draft)) });
  changed();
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
  changed();
}
