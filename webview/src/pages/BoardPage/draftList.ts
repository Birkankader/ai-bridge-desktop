import type { BitbucketAnchor, BitbucketDiff, BitbucketDiffSegment } from '@/shared';
import { diffPath } from './DiffView';
import { placeWords, type Draft } from './reviewDrafts';

/** The kinds a review's findings are filtered by, the worst first: bug, risk, nit, unused, a word of the reviewer's own counting as `nit`, as the core counts it. */
export const KINDS = ['bug', 'risk', 'nit', 'unused'] as const;
export type Kind = typeof KINDS[number];

const RANK: Record<Kind, number> = { bug: 0, risk: 1, nit: 2, unused: 3 };

export function kindOf(severity: string | undefined): Kind {
  return severity === 'bug' || severity === 'risk' || severity === 'unused' ? severity : 'nit';
}

/**
 * The drafts the tab lists as findings: not posted, not discarded. One somebody already said is
 * among them: the problem is still there.
 */
export function openDrafts(drafts: readonly Draft[]): Draft[] {
  return drafts.filter(draft => !draft.posted && !draft.discarded);
}

/** The findings the user can tick and post: open, and not already said by somebody. */
export function choosableDrafts(drafts: readonly Draft[]): Draft[] {
  return openDrafts(drafts).filter(draft => !draft.said);
}

/** How many findings of each kind, of the ones given. */
export function kindCounts(drafts: readonly Draft[]): Record<Kind, number> {
  const counts: Record<Kind, number> = { bug: 0, risk: 0, nit: 0, unused: 0 };
  for (const draft of drafts) counts[kindOf(draft.severity)] += 1;
  return counts;
}

export interface DraftGroup {
  /** The file the drafts are on; null for the ones on the pull request as a whole. */
  path: string | null;
  /**
   * The file is one of the diff's, so its drafts are anchored there. False for a file the
   * reviewer named that the diff does not have, and for the pull request as a whole.
   */
  inDiff: boolean;
  drafts: Draft[];
}

/** The file a draft is about: its anchor's, or the place the reviewer named outside the diff. */
export function draftPath(draft: Pick<Draft, 'anchor' | 'place'>): string | null {
  return draft.anchor?.path || draft.place?.path || null;
}

/** The line a draft is about: its anchor's, or the one the reviewer named that the diff does not show. */
export function draftLine(draft: Pick<Draft, 'anchor' | 'place'>): number | undefined {
  return draft.anchor?.line ?? draft.place?.line ?? undefined;
}

/**
 * A draft's text as the tab shows it. A draft on a file the diff does not have, or on a line it does
 * not show, carries its place at the start of its text, to be posted with it; the tab says the place
 * already (the file's heading and the draft's line), so it is left out of what is shown. Editing
 * shows the whole text.
 */
export function shownText(draft: Pick<Draft, 'text' | 'anchor' | 'place'>): string {
  const written = placeWords(draft.place);
  return draft.text.startsWith(written) ? draft.text.slice(written.length) : draft.text;
}

function byWorstThenLine(a: Draft, b: Draft): number {
  return RANK[kindOf(a.severity)] - RANK[kindOf(b.severity)]
    || (draftLine(a) ?? 0) - (draftLine(b) ?? 0)
    || a.id - b.id;
}

/**
 * The drafts by the file they are on, a file the reviewer named outside the diff included. The
 * ones on the pull request as a whole come first; then the file with the worst finding, more
 * findings first between files alike, then by path. In a file, the worst first, then by line. A
 * discarded draft keeps its place, so its row can be taken back.
 */
export function groupByFile(drafts: readonly Draft[]): DraftGroup[] {
  const groups = new Map<string | null, Draft[]>();
  for (const draft of drafts) {
    const path = draftPath(draft);
    const list = groups.get(path);
    if (list) list.push(draft);
    else groups.set(path, [draft]);
  }
  const worst = (list: Draft[]) => Math.min(...list.map(draft => RANK[kindOf(draft.severity)]));
  return [...groups.entries()]
    .map(([path, list]) => ({
      path,
      inDiff: list.some(draft => Boolean(draft.anchor?.path)),
      drafts: [...list].sort(byWorstThenLine),
    }))
    .sort((a, b) => {
      if ((a.path === null) !== (b.path === null)) return a.path === null ? -1 : 1;
      return worst(a.drafts) - worst(b.drafts)
        || b.drafts.length - a.drafts.length
        || (a.path ?? '').localeCompare(b.path ?? '');
    });
}

/** Why a finding's file cannot be opened: the reviewer named one the change does not touch, Bitbucket cut its diff short, or the file left the diff since the review (`anchored`: it had it then). */
export function outsideTitle(diff: BitbucketDiff | undefined, anchored: boolean): string {
  if (!anchored) return 'findings.notInDiffTitle';
  return diff?.truncated ? 'findings.leftOutTitle' : 'findings.goneTitle';
}

/**
 * Whether the page's diff has the file, to open it there. The review also knows the files Bitbucket
 * left out of a long diff, by name; the page's diff ends before them.
 */
export function diffHasFile(diff: BitbucketDiff | undefined, path: string): boolean {
  return !diff || (diff.diffs ?? []).some(file => diffPath(file) === path || file.source?.toString === path);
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
 * file, or on a line Bitbucket left out of the diff), or when another line has its number since:
 * `code` is what the line said when the draft was written.
 */
export function codeAround(diff: BitbucketDiff | undefined, anchor: BitbucketAnchor | undefined, around = 3, code?: string): CodeLine[] | null {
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
      if (code !== undefined && !lines[at].text.trim().startsWith(code)) return null;
      const start = Math.max(0, at - around);
      return lines.slice(start, at + around + 1).map((line, index) => ({ ...line, hit: start + index === at }));
    }
  }
  return null;
}
