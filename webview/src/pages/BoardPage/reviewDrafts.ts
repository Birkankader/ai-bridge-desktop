import { useSyncExternalStore } from 'react';
import type { BitbucketCommentAnswer, BitbucketReviewDraft, BitbucketReviewRecord, BitbucketReviewTeam } from '@/shared';
import type { PullRequestRef } from './useWork';

/**
 * A review's drafts as the window edits them: the text the user changed, which ones are ticked,
 * which were posted. They start from the review the core saved (`atlassian-reviews.json`), so
 * closing the app does not lose them; what is typed into a draft here lives in the window until
 * it is posted. Nothing here is on Bitbucket until the user posts a draft, and a posted draft is
 * marked, not removed. A draft somebody already said on the pull request (`said`) is a finding
 * that is never ticked or posted. A newer review takes the place of the window's drafts, but never
 * of what the user wrote ([`replace`]).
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
  /** With `edited`: the reviewer's own words, which the finding is known by in the next review. */
  original?: string;
  /**
   * The user edited it and the review now shown does not have its finding: kept for the user's
   * words, with the `commit` it was written at. It is not in the saved review.
   */
  leftover?: boolean;
  /** The commit it was written at, when that is not the review's. */
  commit?: string | null;
  /** It was not posted because its line is not there any more: where posting it again puts it. */
  moved?: 'file' | 'pullRequest';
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
  /** Whether the auditor checked the reviewers' findings (false: merged unchecked; absent: none ran). */
  audited?: boolean;
  /** A limit stopped the auditor before it was done. */
  auditCutShort?: boolean;
  /** What the review may not have read in full; absent when it read all of the change. */
  unread?: BitbucketReviewRecord['unread'];
  /** The models that were asked. */
  models?: string[];
  /** The commit that was reviewed. */
  commit?: string | null;
  /** What became of the review this one replaced; absent for the first review of a pull request. */
  previous?: BitbucketReviewRecord['previous'];
  /** How many new small findings in code unchanged since the review before were left out. */
  heldBack?: number;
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

/** Drafts that left the window for good, for the core to remove from the saved review too. */
export interface GoneDrafts {
  /** Their numbers in the saved review. */
  draftIds: number[];
  /** The review the numbers belong to: they start again in every review. */
  reviewedAt?: string;
}

const NONE: GoneDrafts = { draftIds: [] };
const reviews = new Map<string, Review>();
/** The saved reviews this window already took its drafts from, by key and time: taken once each. */
const seeded = new Set<string>();
/**
 * What the user has typed into a draft's open editor and not finished yet, by the draft's window
 * number: a newer review, or another tab of the page, does not lose it. No reader is told of it,
 * because only the editor draws it.
 */
const typing = new Map<number, string>();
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
    auditCutShort: record.auditCutShort,
    unread: record.unread,
    models: record.models,
    commit: record.commit,
    previous: record.previous,
    heldBack: record.heldBack,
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

/** The place a draft's text starts with when its anchor does not say it, as the core writes it. */
export function placeWords(place: Draft['place']): string {
  return place?.path ? `${place.path}${place.line ? `:${place.line}` : ''}: ` : '';
}

/**
 * The user's own text on a finding a newer review has at another place: the old place it started
 * with gives way to the new one. A place the user took out of the text stays out.
 */
function placedText(text: string, was: Draft['place'], now: Draft['place']): string {
  const [old, place] = [placeWords(was), placeWords(now)];
  if (!text.startsWith(old) || (place && text.startsWith(place))) return text;
  return place + text.slice(old.length);
}

/** The same words, whatever the spacing. */
function wordsOf(draft: Pick<Draft, 'text' | 'original'>): string {
  return (draft.original ?? draft.text).split(/\s+/).join(' ').trim();
}

/**
 * A newer review in place of the window's. A finding both have keeps its row (its window number, so
 * an open editor stays open), the text the user gave it, and its tick when the text to post is
 * still the one they ticked. A draft the user edited whose finding the newer review does not have
 * stays too, unticked and marked (`leftover`): the user's words leave only when the user says so.
 */
function replace(key: string, record: BitbucketReviewRecord, gone: GoneDrafts): void {
  const old = reviews.get(key);
  const next = fromRecord(record);
  // What the user discarded while the newer review ran is not in it either, whatever that review
  // carried over: the core is told now.
  if (gone.reviewedAt && record.previous?.reviewedAt === gone.reviewedAt) {
    next.drafts = next.drafts.filter(draft => draft.earlier === undefined || !gone.draftIds.includes(draft.earlier));
  }
  if (old) {
    // The core's numbers are of the review it replaced; a window that missed one goes by the words.
    const numbered = Boolean(old.reviewedAt) && record.previous?.reviewedAt === old.reviewedAt;
    const left = [...old.drafts];
    const take = (is: (draft: Draft) => boolean) => {
      const at = left.findIndex(is);
      return at < 0 ? undefined : left.splice(at, 1)[0];
    };
    next.drafts = next.drafts.map(draft => {
      const before = (numbered && draft.earlier !== undefined ? take(each => each.draftId === draft.earlier) : undefined)
        ?? take(each => (!numbered || each.leftover === true)
          && wordsOf(each) === wordsOf(draft)
          && (each.anchor?.path ?? each.place?.path) === (draft.anchor?.path ?? draft.place?.path));
      if (!before) return draft;
      const mine = before.edited && !before.posted
        ? { text: placedText(before.text, before.place, draft.place), edited: true, original: draft.text }
        : {};
      const text = mine.text ?? draft.text;
      // Posted while the newer review was being saved: this window knows it before the core's record does.
      const posted = draft.posted || before.posted;
      return {
        ...draft, ...mine, id: before.id, posted,
        selected: before.selected && text === before.text && !posted && !draft.said,
      };
    });
    const mine = left.filter(draft => !draft.posted && (draft.edited || typing.has(draft.id)));
    // It is no finding of the newer review, so it is not one that review did not check again either.
    next.drafts.push(...mine.map(({ draftId: _, earlier: __, error: ___, carriedOver: ____, ...draft }) => ({
      ...draft, leftover: true, selected: false, commit: draft.commit ?? old.commit,
    })));
  }
  reviews.set(key, next);
  changed();
}

/**
 * A review the user just asked for: it replaces what the window had, unless the core's push of the
 * same review came first. The answer is the discarded drafts of the replaced review.
 */
export function setReview(ref: PullRequestRef, record: BitbucketReviewRecord): GoneDrafts {
  const key = keyOf(ref);
  if (record.reviewedAt) {
    if (reviews.get(key)?.reviewedAt === record.reviewedAt) {
      takeMarks(ref, record);
      return NONE;
    }
    seeded.add(`${key}@${record.reviewedAt}`);
  }
  const gone = takeDiscarded(ref);
  replace(key, record, gone);
  return gone;
}

/**
 * The review the core has saved, taken once: a newer saved review replaces the window's drafts
 * ([`replace`]), the same one never does (the user's edits and discards in this window stand). The same review
 * saved again brings only its marks ([`takeMarks`]). The answer is the discarded drafts of the
 * review a newer one replaced.
 */
export function seedReview(ref: PullRequestRef, record: BitbucketReviewRecord | null | undefined): GoneDrafts {
  if (!record?.reviewedAt) return NONE;
  const key = keyOf(ref);
  const mark = `${key}@${record.reviewedAt}`;
  if (seeded.has(mark)) {
    takeMarks(ref, record);
    return NONE;
  }
  seeded.add(mark);
  const gone = takeDiscarded(ref);
  replace(key, record, gone);
  return gone;
}

/**
 * What the saved review says since, on the window's copy of it: its number, verdict and counts
 * (worked out again when drafts were discarded), and on its drafts posted, or already said by
 * somebody (which unticks it). The answer is how many drafts the window had ticked that the core
 * found already said.
 */
export function takeMarks(ref: PullRequestRef, record: BitbucketReviewRecord | null | undefined): number {
  const key = keyOf(ref);
  const review = reviews.get(key);
  if (!review || !record || (record.reviewedAt && review.reviewedAt !== record.reviewedAt)) return 0;
  const byId = new Map((record.drafts ?? []).flatMap(draft => (draft.id === undefined ? [] : [[draft.id, draft] as const])));
  const { score, verdict, counts } = record;
  let touched = score !== review.score || verdict !== review.verdict || JSON.stringify(counts) !== JSON.stringify(review.counts);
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
    reviews.set(key, { ...review, score, verdict, counts, drafts });
    changed();
  }
  return unticked;
}

/** The window's review of a pull request now, outside a render. */
export function currentReview(ref: PullRequestRef): Review | null {
  return reviews.get(keyOf(ref)) ?? null;
}

/**
 * The core did not post a draft (`moved`), and says the place that is left for it. `sent` is the
 * draft as it was sent, from the review made at `reviewedAt`: what the user wrote into the row
 * meanwhile stays, and a newer review that came meanwhile knows the place itself.
 */
export function moveDraft(ref: PullRequestRef, sent: Draft, reviewedAt: string | undefined, left: Omit<Extract<BitbucketCommentAnswer, { status: 'moved' }>, 'status'>): void {
  const review = currentReview(ref);
  const row = review?.drafts.find(draft => draft.id === sent.id);
  if (!row || (review?.reviewedAt !== reviewedAt && !row.leftover)) return;
  const text = row.text === sent.text ? left.text ?? row.text : left.anchor ? row.text : placedText(row.text, row.place, left.place);
  updateDraft(ref, sent.id, left.anchor
    ? { anchor: left.anchor, place: undefined, text, moved: 'file', error: undefined }
    : { anchor: undefined, place: left.place, text, moved: 'pullRequest', error: undefined });
}

export function updateDraft(ref: PullRequestRef, id: number, patch: Partial<Draft>): void {
  const review = reviews.get(keyOf(ref));
  if (!review) return;
  reviews.set(keyOf(ref), { ...review, drafts: review.drafts.map(draft => (draft.id === id ? { ...draft, ...patch } : draft)) });
  changed();
}

/** The user's own words for a draft; the reviewer's are kept beside them, to know the finding by. */
export function editDraft(ref: PullRequestRef, draft: Draft, text: string): void {
  const original = draft.original ?? draft.text;
  updateDraft(ref, draft.id, { text, edited: text !== original || draft.leftover, original });
}

/** Keeps what is being typed into a draft's editor; `null` once the user is done or cancelled. */
export function keepTyped(id: number, text: string | null): void {
  if (text === null) typing.delete(id);
  else typing.set(id, text);
}

export function typedText(id: number): string | undefined {
  return typing.get(id);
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
export function takeDiscarded(ref: PullRequestRef): GoneDrafts {
  return take(ref, draft => Boolean(draft.discarded));
}

/** Every draft that is not on Bitbucket leaves the window; the review and its posted drafts stay. */
export function takeUnposted(ref: PullRequestRef): GoneDrafts {
  return take(ref, draft => !draft.posted);
}

function take(ref: PullRequestRef, leaves: (draft: Draft) => boolean): GoneDrafts {
  const review = reviews.get(keyOf(ref));
  const gone = review?.drafts.filter(leaves) ?? [];
  if (!review || gone.length === 0) return NONE;
  reviews.set(keyOf(ref), { ...review, drafts: review.drafts.filter(draft => !leaves(draft)) });
  changed();
  return { draftIds: gone.flatMap(draft => (draft.draftId === undefined ? [] : [draft.draftId])), reviewedAt: review.reviewedAt };
}

export function removeDraft(ref: PullRequestRef, id: number): void {
  const review = reviews.get(keyOf(ref));
  if (!review) return;
  reviews.set(keyOf(ref), { ...review, drafts: review.drafts.filter(draft => draft.id !== id) });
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
  typing.clear();
  changed();
}
