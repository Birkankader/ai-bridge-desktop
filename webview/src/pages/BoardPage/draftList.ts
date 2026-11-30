import type { BitbucketAnchor, BitbucketDiff, BitbucketDiffSegment } from '@/shared';
import { diffPath } from './DiffView';
import type { Draft } from './reviewDrafts';

/** The kinds a review's findings are filtered by, the worst first. A word of the reviewer's own is `other`. */
export const KINDS = ['bug', 'risk', 'nit', 'other'] as const;
export type Kind = typeof KINDS[number];

const RANK: Record<Kind, number> = { bug: 0, risk: 1, nit: 2, other: 3 };

export function kindOf(severity: string | undefined): Kind {
  return severity === 'bug' || severity === 'risk' || severity === 'nit' ? severity : 'other';
}

/** The drafts the tab lists as findings: not posted, not discarded. */
export function openDrafts(drafts: readonly Draft[]): Draft[] {
  return drafts.filter(draft => !draft.posted && !draft.discarded);
}

/** How many findings of each kind, of the ones given. */
export function kindCounts(drafts: readonly Draft[]): Record<Kind, number> {
  const counts: Record<Kind, number> = { bug: 0, risk: 0, nit: 0, other: 0 };
  for (const draft of drafts) counts[kindOf(draft.severity)] += 1;
  return counts;
}

export interface DraftGroup {
  /** The file the drafts are on; null for the ones on the pull request as a whole. */
  path: string | null;
  drafts: Draft[];
}

function byWorstThenLine(a: Draft, b: Draft): number {
  return RANK[kindOf(a.severity)] - RANK[kindOf(b.severity)]
    || (a.anchor?.line ?? 0) - (b.anchor?.line ?? 0)
    || a.id - b.id;
}

/**
 * The drafts by the file they are on. The ones on the pull request as a whole come first; then the
 * file with the worst finding, more findings first between files alike, then by path. In a file,
 * the worst first, then by line. A discarded draft keeps its place, so its row can be taken back.
 */
export function groupByFile(drafts: readonly Draft[]): DraftGroup[] {
  const groups = new Map<string | null, Draft[]>();
  for (const draft of drafts) {
    const path = draft.anchor?.path || null;
    const list = groups.get(path);
    if (list) list.push(draft);
    else groups.set(path, [draft]);
  }
  const worst = (list: Draft[]) => Math.min(...list.map(draft => RANK[kindOf(draft.severity)]));
  return [...groups.entries()]
    .map(([path, list]) => ({ path, drafts: [...list].sort(byWorstThenLine) }))
    .sort((a, b) => {
      if ((a.path === null) !== (b.path === null)) return a.path === null ? -1 : 1;
      return worst(a.drafts) - worst(b.drafts)
        || b.drafts.length - a.drafts.length
        || (a.path ?? '').localeCompare(b.path ?? '');
    });
}

/** One line of a draft's code, as the diff has it. */
export interface CodeLine {
  type: BitbucketDiffSegment['type'];
  /** The line's number before the change; absent on an added line. */
  source?: number;
  /** The line's number after the change; absent on a removed line. */
  destination?: number;
  text: string;
  /** The line the draft is about. */
  hit: boolean;
}

/** The side of the diff an anchor names: a removed line is on the old side, any other on the new. */
export function anchorSide(anchor: BitbucketAnchor): 'old' | 'new' {
  return anchor.lineType === 'REMOVED' || anchor.fileType === 'FROM' ? 'old' : 'new';
}

/**
 * The lines around a draft's line, from the diff the page already has: up to `around` on each
 * side, within the line's own hunk. Null when the diff does not hold that line (a draft on a whole
 * file, or on a line Bitbucket left out of the diff).
 */
export function codeAround(diff: BitbucketDiff | undefined, anchor: BitbucketAnchor | undefined, around = 3): CodeLine[] | null {
  if (!diff || !anchor?.path || !anchor.line) return null;
  const old = anchorSide(anchor) === 'old';
  for (const file of diff.diffs ?? []) {
    if (diffPath(file) !== anchor.path && file.source?.toString !== anchor.path) continue;
    for (const hunk of file.hunks ?? []) {
      const lines = hunk.segments.flatMap(segment => segment.lines.map(line => ({
        type: segment.type,
        source: segment.type === 'ADDED' ? undefined : line.source,
        destination: segment.type === 'REMOVED' ? undefined : line.destination,
        text: line.line,
      })));
      // A number is one line on its own side: a removed or unchanged line on the old, any but a removed one on the new.
      const at = lines.findIndex(line => (old
        ? line.type !== 'ADDED' && line.source === anchor.line
        : line.type !== 'REMOVED' && line.destination === anchor.line));
      if (at < 0) continue;
      const start = Math.max(0, at - around);
      return lines.slice(start, at + around + 1).map((line, index) => ({ ...line, hit: start + index === at }));
    }
  }
  return null;
}
