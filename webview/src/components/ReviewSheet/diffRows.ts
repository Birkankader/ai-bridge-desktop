import { parseDiffFromFile, type FileDiffMetadata } from '@pierre/diffs';
import { changeBlocksOf, type ChangeBlock } from '@/pages/DiffPage/changeBlocks';

/** One drawn line of a unified diff. */
export interface DiffRow {
  kind: 'context' | 'add' | 'del';
  /** Line number in the file as it is on disk; null on an added line. */
  oldNo: number | null;
  /** Line number in the proposal; null on a removed line. */
  newNo: number | null;
  text: string;
}

/**
 * One change block with the lines around it: the unit the reviewer decides on,
 * drawn as one card (board 2B's "hunk").
 *
 * `block` is what `changeBlocksOf` numbers, so `block.index` is the index the
 * hunk decisions use.
 */
export interface DiffCard {
  block: ChangeBlock;
  rows: DiffRow[];
  added: number;
  removed: number;
  /** The line the card is named by: the first proposed line, or the first removed one for a pure removal. */
  line: number;
  /** True when `line` counts the file as it is on disk (the block only removes). */
  lineIsRemoved: boolean;
}

/** Unchanged lines kept on each side of a block, as `git diff` does. */
export const CONTEXT_LINES = 3;

/** A line without its terminator: the diff library keeps `\n` (and `\r\n`) on every line. */
function clean(line: string | undefined): string {
  return (line ?? '').replace(/\r?\n$/, '');
}

/**
 * The cards of [diff], one per change block, in file order.
 *
 * Built from the same blocks the decisions are keyed on, never from the
 * backend's hunks: the backend merges edits within three lines of each other,
 * the blocks keep them apart, and a card has to be exactly one decision.
 *
 * The unchanged lines between two blocks are shared out between them, so a line
 * is never drawn twice: the first card gets the upper half (rounded up), the
 * second the lower, each capped at [context].
 */
export function buildDiffCards(diff: FileDiffMetadata, context = CONTEXT_LINES): DiffCard[] {
  const blocks = changeBlocksOf(diff);
  const added = diff.additionLines;
  const removed = diff.deletionLines;

  /** How the unchanged lines between two points split: [forTheCardAbove, forTheCardBelow]. */
  const shareOf = (gap: number): [number, number] => {
    const shown = Math.min(Math.max(gap, 0), context * 2);
    return [Math.ceil(shown / 2), Math.floor(shown / 2)];
  };

  return blocks.map((block, i) => {
    const newIndex = block.newStart - 1;
    const oldIndex = block.oldStart - 1;
    const newEnd = newIndex + block.newLines;

    const previous = blocks[i - 1];
    const next = blocks[i + 1];
    const gapBefore = previous ? newIndex - (previous.newStart - 1 + previous.newLines) : newIndex;
    const gapAfter = next ? next.newStart - 1 - newEnd : added.length - newEnd;

    const before = previous ? shareOf(gapBefore)[1] : Math.min(context, Math.max(gapBefore, 0));
    const after = next ? shareOf(gapAfter)[0] : Math.min(context, Math.max(gapAfter, 0));

    const rows: DiffRow[] = [];
    for (let k = before; k >= 1; k--) {
      rows.push({ kind: 'context', oldNo: oldIndex - k + 1, newNo: newIndex - k + 1, text: clean(added[newIndex - k]) });
    }
    for (let k = 0; k < block.oldLines; k++) {
      rows.push({ kind: 'del', oldNo: oldIndex + k + 1, newNo: null, text: clean(removed[oldIndex + k]) });
    }
    for (let k = 0; k < block.newLines; k++) {
      rows.push({ kind: 'add', oldNo: null, newNo: newIndex + k + 1, text: clean(added[newIndex + k]) });
    }
    for (let k = 0; k < after; k++) {
      rows.push({
        kind: 'context',
        oldNo: oldIndex + block.oldLines + k + 1,
        newNo: newEnd + k + 1,
        text: clean(added[newEnd + k]),
      });
    }

    const lineIsRemoved = block.newLines === 0;
    return {
      block,
      rows,
      added: block.newLines,
      removed: block.oldLines,
      line: lineIsRemoved ? block.oldStart : block.newStart,
      lineIsRemoved,
    };
  });
}

/** The diff of two texts, as the review draws it. */
export function diffOfTexts(name: string, oldContent: string, newContent: string): FileDiffMetadata {
  return parseDiffFromFile({ name, contents: oldContent }, { name, contents: newContent });
}

/** Lines added and removed across a whole change. */
export function countChanges(oldContent: string, newContent: string): { added: number; removed: number } {
  let added = 0;
  let removed = 0;
  for (const block of changeBlocksOf(diffOfTexts('file', oldContent, newContent))) {
    added += block.newLines;
    removed += block.oldLines;
  }
  return { added, removed };
}

/**
 * A hunk of the CLI's `structuredPatch`, which every Edit and Write result
 * carries: the lines are prefixed ' ', '+' and '-'.
 */
export interface StructuredPatchHunk {
  oldStart: number;
  oldLines: number;
  newStart: number;
  newLines: number;
  lines: string[];
}

/** Whether [value] has the shape of a structured patch. Anything else is not drawn. */
export function isStructuredPatch(value: unknown): value is StructuredPatchHunk[] {
  return (
    Array.isArray(value) &&
    value.length > 0 &&
    value.every(
      (h) =>
        h !== null &&
        typeof h === 'object' &&
        Number.isInteger((h as StructuredPatchHunk).oldStart) &&
        Number.isInteger((h as StructuredPatchHunk).newStart) &&
        Array.isArray((h as StructuredPatchHunk).lines),
    )
  );
}

/**
 * The hunks of `git diff`'s own text, in the shape the CLI's structured patch has, so they draw the
 * same way. The header's counts say where a hunk ends, so a changed line that itself begins with
 * `@@` or `diff --git` is read as the line it is. Empty for a diff with no hunks (a binary file, a
 * mode change): the caller shows git's text.
 */
export function parseUnifiedDiff(text: string): StructuredPatchHunk[] {
  const hunks: StructuredPatchHunk[] = [];
  const lines = text.split('\n');
  for (let at = 0; at < lines.length; at++) {
    const header = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/.exec(lines[at]);
    if (!header) continue;
    const oldLines = header[2] === undefined ? 1 : Number(header[2]);
    const newLines = header[4] === undefined ? 1 : Number(header[4]);
    const hunk: StructuredPatchHunk = { oldStart: Number(header[1]), oldLines, newStart: Number(header[3]), newLines, lines: [] };
    let oldLeft = oldLines;
    let newLeft = newLines;
    while (at + 1 < lines.length && (oldLeft > 0 || newLeft > 0 || lines[at + 1].startsWith('\\'))) {
      at += 1;
      const line = lines[at];
      if (line.startsWith('+')) newLeft -= 1;
      else if (line.startsWith('-')) oldLeft -= 1;
      else if (!line.startsWith('\\')) {
        oldLeft -= 1;
        newLeft -= 1;
      }
      hunk.lines.push(line);
    }
    hunks.push(hunk);
  }
  return hunks;
}

/**
 * Cards from a structured patch: the lines the CLI itself recorded for the
 * write, with their real line numbers.
 *
 * Each run of changed lines is a card, with its neighbours as context. Used for
 * edits that are already applied, where it is the most faithful source there is:
 * the CLI computed it against the file it actually wrote.
 */
export function cardsFromStructuredPatch(patch: StructuredPatchHunk[]): DiffCard[] {
  const cards: DiffCard[] = [];
  let index = 0;

  for (const hunk of patch) {
    let oldNo = hunk.oldStart;
    let newNo = hunk.newStart;
    const rows: DiffRow[] = [];
    for (const raw of hunk.lines) {
      const marker = raw[0];
      const text = raw.slice(1).replace(/\r$/, '');
      if (marker === '+') rows.push({ kind: 'add', oldNo: null, newNo: newNo++, text });
      else if (marker === '-') rows.push({ kind: 'del', oldNo: oldNo++, newNo: null, text });
      else if (marker === '\\') continue; // "\ No newline at end of file"
      else rows.push({ kind: 'context', oldNo: oldNo++, newNo: newNo++, text });
    }
    cards.push(...splitIntoCards(rows, index));
    index = cards.length;
  }

  return cards;
}

/**
 * Cards from two snippets whose position in the file is unknown: the old and
 * new strings of an Edit that carries no result. Line numbers are left off
 * rather than guessed.
 */
export function cardsFromSnippets(oldText: string, newText: string, firstIndex = 0): DiffCard[] {
  const diff = diffOfTexts('snippet', oldText, newText);
  return buildDiffCards(diff).map((card, i) => ({
    ...card,
    block: { ...card.block, index: firstIndex + i },
    rows: card.rows.map((row) => ({ ...row, oldNo: null, newNo: null })),
  }));
}

/** Cut a hunk's rows into cards at the unchanged stretches between its changes. */
function splitIntoCards(rows: DiffRow[], firstIndex: number): DiffCard[] {
  const cards: DiffCard[] = [];
  const firstChange = rows.findIndex((r) => r.kind !== 'context');
  if (firstChange === -1) return cards;

  // One card per hunk: a patch hunk is already a run of changes with its three
  // lines of context either side. Splitting it further would need decisions
  // the read-only view does not have.
  const added = rows.filter((r) => r.kind === 'add').length;
  const removed = rows.filter((r) => r.kind === 'del').length;
  const first = rows[firstChange];
  const lineIsRemoved = rows.every((r) => r.kind !== 'add');
  const line = (lineIsRemoved ? first.oldNo : rows.find((r) => r.kind === 'add')?.newNo) ?? 1;
  cards.push({
    block: {
      index: firstIndex,
      newStart: rows.find((r) => r.newNo !== null)?.newNo ?? 1,
      newLines: added,
      oldStart: rows.find((r) => r.oldNo !== null)?.oldNo ?? 1,
      oldLines: removed,
    },
    rows,
    added,
    removed,
    line,
    lineIsRemoved,
  });
  return cards;
}
