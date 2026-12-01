import type { DiffRow } from './diffRows';

/** A run of characters of one line, `start` included and `end` not. */
export interface TextRange {
  start: number;
  end: number;
}

/**
 * Words, runs of whitespace and single other characters: the units a changed line is compared in.
 * Finer than words alone, so `count + 1` → `value + step` marks the two names and not the `+`.
 */
const UNIT = /[\p{L}\p{N}_$]+|\s+|[^\p{L}\p{N}_$\s]/gu;

/** Past this many unit pairs a line is not compared: the table would cost more than the mark is worth. */
const MAX_CELLS = 40_000;

/**
 * Below this share of a line's visible characters left as they were, the two lines are not one line
 * changed but one line replaced by another, and marking nearly all of both would say nothing.
 */
const MIN_KEPT = 0.35;

function unitsOf(text: string): string[] {
  return text.match(UNIT) ?? [];
}

function visibleLength(units: readonly string[], kept: readonly boolean[] | null): number {
  let length = 0;
  units.forEach((unit, index) => {
    if ((kept === null || kept[index]) && unit.trim() !== '') length += unit.length;
  });
  return length;
}

/** The ranges of the units not kept, with whitespace between two changed units counted as changed. */
function rangesOf(units: readonly string[], kept: readonly boolean[]): TextRange[] {
  const changed = kept.map((value) => !value);
  // A space between two changed words is part of the change as a reader sees it: `a b` → `x y`
  // marks `x y`, not `x` and `y` with a gap.
  for (let index = 1; index < units.length - 1; index += 1) {
    if (!changed[index] && units[index].trim() === '' && changed[index - 1] && changed[index + 1]) changed[index] = true;
  }
  const ranges: TextRange[] = [];
  let offset = 0;
  units.forEach((unit, index) => {
    const end = offset + unit.length;
    if (changed[index]) {
      const last = ranges[ranges.length - 1];
      if (last && last.end === offset) last.end = end;
      else ranges.push({ start: offset, end });
    }
    offset = end;
  });
  return ranges;
}

/**
 * What changed inside one line that became another: the ranges of the old text that went and of the
 * new text that came, by a longest common subsequence of their units. Null when the two lines have
 * too little in common to be read as one line edited, when either is too long to compare, or when
 * nothing inside them differs.
 */
export function changedRanges(oldText: string, newText: string): { old: TextRange[]; new: TextRange[] } | null {
  const a = unitsOf(oldText);
  const b = unitsOf(newText);
  if (a.length === 0 || b.length === 0 || a.length * b.length > MAX_CELLS) return null;

  // lengths[i][j]: the longest common run of units of a[i..] and b[j..].
  const width = b.length + 1;
  const lengths = new Uint16Array((a.length + 1) * width);
  for (let i = a.length - 1; i >= 0; i -= 1) {
    for (let j = b.length - 1; j >= 0; j -= 1) {
      lengths[i * width + j] = a[i] === b[j]
        ? lengths[(i + 1) * width + j + 1] + 1
        : Math.max(lengths[(i + 1) * width + j], lengths[i * width + j + 1]);
    }
  }
  const keptA = new Array<boolean>(a.length).fill(false);
  const keptB = new Array<boolean>(b.length).fill(false);
  for (let i = 0, j = 0; i < a.length && j < b.length;) {
    if (a[i] === b[j]) {
      keptA[i] = true;
      keptB[j] = true;
      i += 1;
      j += 1;
    } else if (lengths[(i + 1) * width + j] >= lengths[i * width + j + 1]) {
      i += 1;
    } else {
      j += 1;
    }
  }

  const longest = Math.max(visibleLength(a, null), visibleLength(b, null));
  if (longest === 0 || visibleLength(a, keptA) / longest < MIN_KEPT) return null;
  const old = rangesOf(a, keptA);
  const added = rangesOf(b, keptB);
  if (old.length === 0 && added.length === 0) return null;
  return { old, new: added };
}

/**
 * The changed ranges of every row of a card that is one side of a changed line, by the row's
 * position. A run of removed rows followed at once by a run of added rows is read as those lines
 * edited in place, paired in order, as `git diff --word-diff` and the code review sites pair them;
 * the rows left over on the longer side were only removed or only added and get no ranges.
 */
export function inlineChangesOf(rows: readonly DiffRow[]): Map<number, TextRange[]> {
  const result = new Map<number, TextRange[]>();
  let position = 0;
  while (position < rows.length) {
    if (rows[position].kind !== 'del') {
      position += 1;
      continue;
    }
    const removedStart = position;
    while (position < rows.length && rows[position].kind === 'del') position += 1;
    const addedStart = position;
    while (position < rows.length && rows[position].kind === 'add') position += 1;
    const pairs = Math.min(addedStart - removedStart, position - addedStart);
    for (let offset = 0; offset < pairs; offset += 1) {
      const ranges = changedRanges(rows[removedStart + offset].text, rows[addedStart + offset].text);
      if (!ranges) continue;
      if (ranges.old.length > 0) result.set(removedStart + offset, ranges.old);
      if (ranges.new.length > 0) result.set(addedStart + offset, ranges.new);
    }
  }
  return result;
}

/** A piece of a line to draw: its text, the style it came with, and whether it is inside a changed range. */
export interface MarkedPiece<Style> {
  content: string;
  style?: Style;
  changed: boolean;
}

/**
 * Cut a line's pieces (its syntax tokens, or the whole text as one) where a changed range starts or
 * ends, so each piece is changed or not and keeps the style it had.
 */
export function markPieces<Style>(
  pieces: ReadonlyArray<{ content: string; style?: Style }>,
  ranges: readonly TextRange[],
): MarkedPiece<Style>[] {
  const result: MarkedPiece<Style>[] = [];
  let offset = 0;
  let next = 0;
  for (const piece of pieces) {
    let cut = 0;
    while (cut < piece.content.length) {
      const at = offset + cut;
      while (next < ranges.length && ranges[next].end <= at) next += 1;
      const range = ranges[next];
      const inside = range !== undefined && range.start <= at;
      const stop = inside ? range.end : range !== undefined ? range.start : Infinity;
      const length = Math.min(piece.content.length - cut, stop - at);
      result.push({ content: piece.content.slice(cut, cut + length), style: piece.style, changed: inside });
      cut += length;
    }
    offset += piece.content.length;
  }
  return result;
}
