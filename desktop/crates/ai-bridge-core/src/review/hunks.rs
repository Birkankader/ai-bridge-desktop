//! Split a proposed file change into hunks and rebuild it from the ones the user kept - the
//! "accept 8 of these 10 edits" ask in issue #109.
//!
//! Ports `backend/src/core/features/hunks.ts` (and the `Hunk` / `AcceptedRange` types of
//! `backend/src/shared/hunk.ts`) with its tests.
//!
//! A hunk here is a run of changed lines with its surrounding context, the same unit `git add -p`
//! offers. Anything finer (a single line of a paired delete/insert) produces combinations that
//! cannot be written; anything coarser is the whole-file approve there already was.
//!
//! Plain Rust rather than a diff crate, as the Node code was plain TypeScript: the algorithm is a
//! line LCS plus grouping, and a dependency would cost more than it saves. Lines are compared as
//! text, so UTF-8 versus UTF-16 makes no difference to the result.

use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;

/// How many unchanged lines to keep either side of a change, as `git diff` does.
const CONTEXT_LINES: usize = 3;

/// The cap on the LCS table (`(n + 1) * (m + 1)` cells), so a generated megabyte-long file cannot
/// stall the permission prompt.
const DIFF_BAIL: usize = 4_000_000;

/// One run of changed lines with its surrounding context - the unit a reviewer picks by. Serialized
/// with the field names the webview reads (`Hunk` in `shared/hunk.ts`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hunk {
    /// Stable identity for the WebView to select by; index in the hunk list.
    pub index: usize,
    /// 1-based first line of this hunk in the original file.
    pub old_start: usize,
    /// Number of original lines this hunk spans.
    pub old_lines: usize,
    /// 1-based first line of this hunk in the proposed file.
    pub new_start: usize,
    /// Number of proposed lines this hunk spans.
    pub new_lines: usize,
    /// Unified-diff body: ' ' context, '-' removed, '+' added.
    pub lines: Vec<String>,
}

/// A region of the proposed file the reviewer chose to keep, in 0-based end-exclusive lines.
///
/// Ranges rather than hunk numbers, because the surfaces that draw the controls do not agree on
/// where a change divides; a range carries its own meaning, so whoever draws the controls decides
/// the units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AcceptedRange {
    /// First proposed line kept, 0-based.
    pub new_start: usize,
    /// One past the last proposed line kept.
    pub new_end: usize,
    /// First original line this replaces, 0-based.
    pub old_start: usize,
    /// One past the last original line it replaces.
    pub old_end: usize,
}

impl AcceptedRange {
    /// A range off the wire, or `None` when it is not usable: all four of `oldStart`, `oldEnd`,
    /// `newStart`, `newEnd` must be whole numbers (`isAcceptedRange`).
    ///
    /// A negative number is dropped too, which `Number.isInteger` would have let through: there is
    /// no line before the first, and a slice from the end of the file is not what a reviewer meant.
    pub fn from_json(value: &Value) -> Option<Self> {
        let object = value.as_object()?;
        let field = |key: &str| object.get(key).and_then(whole_number);
        Some(Self {
            old_start: field("oldStart")?,
            old_end: field("oldEnd")?,
            new_start: field("newStart")?,
            new_end: field("newEnd")?,
        })
    }
}

/// A JSON number that is a non-negative whole number.
fn whole_number(value: &Value) -> Option<usize> {
    let number = value.as_number()?;
    if let Some(whole) = number.as_u64() {
        return usize::try_from(whole).ok();
    }
    let float = number.as_f64()?;
    // 2^53: the largest range in which a double still names every integer.
    (float.fract() == 0.0 && (0.0..=9_007_199_254_740_992.0).contains(&float))
        .then_some(float as usize)
}

/// The first proposed line `hunk` actually changes, 1-based (`firstChangedLine`).
///
/// Not `new_start`, which is where the hunk begins - three lines of context earlier, as `git diff`
/// writes them. Falls back to `new_start` for a hunk that only deletes.
pub fn first_changed_line(hunk: &Hunk) -> usize {
    let mut line = hunk.new_start;
    for entry in &hunk.lines {
        if entry.starts_with('+') {
            return line;
        }
        // Only context and additions advance the proposed side's line count.
        if !entry.starts_with('-') {
            line += 1;
        }
    }
    hunk.new_start
}

/// The region `hunk` covers, as an [`AcceptedRange`] (`hunkToAcceptedRange`): a hunk counts from 1
/// and carries a length, a range counts from 0 and ends one past its last line.
pub fn hunk_to_accepted_range(hunk: &Hunk) -> AcceptedRange {
    AcceptedRange {
        old_start: hunk.old_start.saturating_sub(1),
        old_end: hunk.old_start.saturating_sub(1) + hunk.old_lines,
        new_start: hunk.new_start.saturating_sub(1),
        new_end: hunk.new_start.saturating_sub(1) + hunk.new_lines,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OpKind {
    Equal,
    Delete,
    Insert,
}

#[derive(Debug, Clone, Copy)]
struct Op<'a> {
    kind: OpKind,
    line: &'a str,
}

/// Longest-common-subsequence diff over whole lines.
///
/// Quadratic in the number of lines, which is fine for the file sizes a single tool call touches;
/// `bail` caps it. `None` when the table would be larger than that.
fn diff_lines<'a>(old: &[&'a str], new: &[&'a str], bail: usize) -> Option<Vec<Op<'a>>> {
    let n = old.len();
    let m = new.len();
    if (n + 1).saturating_mul(m + 1) > bail {
        return None;
    }
    let width = m + 1;

    // lcs[i * width + j] = length of the LCS of old[i..] and new[j..]
    let mut lcs = vec![0u32; (n + 1) * width];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[i * width + j] = if old[i] == new[j] {
                lcs[(i + 1) * width + j + 1] + 1
            } else {
                lcs[(i + 1) * width + j].max(lcs[i * width + j + 1])
            };
        }
    }

    let mut ops = Vec::with_capacity(n.max(m));
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if old[i] == new[j] {
            ops.push(Op {
                kind: OpKind::Equal,
                line: old[i],
            });
            i += 1;
            j += 1;
        } else if lcs[(i + 1) * width + j] >= lcs[i * width + j + 1] {
            ops.push(Op {
                kind: OpKind::Delete,
                line: old[i],
            });
            i += 1;
        } else {
            ops.push(Op {
                kind: OpKind::Insert,
                line: new[j],
            });
            j += 1;
        }
    }
    while i < n {
        ops.push(Op {
            kind: OpKind::Delete,
            line: old[i],
        });
        i += 1;
    }
    while j < m {
        ops.push(Op {
            kind: OpKind::Insert,
            line: new[j],
        });
        j += 1;
    }
    Some(ops)
}

/// Text as lines, remembering whether it ended with a newline so the rebuild can restore the file
/// exactly. A trailing newline would otherwise come back as a phantom empty last line.
pub(crate) fn split_lines(text: &str) -> (Vec<&str>, bool) {
    if text.is_empty() {
        return (Vec::new(), false);
    }
    let trailing_newline = text.ends_with('\n');
    let body = if trailing_newline {
        &text[..text.len() - 1]
    } else {
        text
    };
    (body.split('\n').collect(), trailing_newline)
}

pub(crate) fn join_lines(lines: &[&str], trailing_newline: bool) -> String {
    if lines.is_empty() {
        return String::new();
    }
    let mut joined = lines.join("\n");
    if trailing_newline {
        joined.push('\n');
    }
    joined
}

/// `lines.slice(start, end)`: both ends clamped to the list, nothing when they cross.
fn slice<'a, 'b>(lines: &'b [&'a str], start: usize, end: usize) -> &'b [&'a str] {
    let end = end.min(lines.len());
    if start >= end {
        &[]
    } else {
        &lines[start..end]
    }
}

/// The hunks between `old_content` and `new_content`.
///
/// An empty list when the two are identical, and `None` when the diff was too large to compute -
/// callers treat that as "offer whole-file approval only" rather than showing a partial or wrong
/// split.
pub fn compute_hunks(old_content: &str, new_content: &str) -> Option<Vec<Hunk>> {
    let (old_lines, _) = split_lines(old_content);
    let (new_lines, _) = split_lines(new_content);
    let ops = diff_lines(&old_lines, &new_lines, DIFF_BAIL)?;
    Some(hunks_of(&ops))
}

fn hunks_of(ops: &[Op<'_>]) -> Vec<Hunk> {
    let mut hunks: Vec<Hunk> = Vec::new();
    let mut old_line_no = 1usize;
    let mut new_line_no = 1usize;
    let mut cursor = 0usize;

    while cursor < ops.len() {
        if ops[cursor].kind == OpKind::Equal {
            old_line_no += 1;
            new_line_no += 1;
            cursor += 1;
            continue;
        }

        // Walk back over the context that precedes this change.
        let mut start = cursor;
        let mut leading = 0usize;
        while start > 0 && ops[start - 1].kind == OpKind::Equal && leading < CONTEXT_LINES {
            start -= 1;
            leading += 1;
        }

        // Extend through the change, absorbing short runs of context that sit between two
        // changes - splitting there would offer the user two hunks they could only sensibly
        // accept together.
        let mut end = cursor;
        let mut trailing_run = 0usize;
        while end < ops.len() {
            if ops[end].kind == OpKind::Equal {
                trailing_run += 1;
                if trailing_run > CONTEXT_LINES * 2 {
                    break;
                }
            } else {
                trailing_run = 0;
            }
            end += 1;
        }
        // Drop context beyond the allowance from the tail of the hunk.
        let mut tail = end;
        let mut kept = 0usize;
        while tail > cursor && ops[tail - 1].kind == OpKind::Equal {
            if kept < CONTEXT_LINES {
                kept += 1;
            }
            tail -= 1;
        }
        end = (cursor + 1).max(tail + kept);

        let old_start = old_line_no.saturating_sub(leading);
        let new_start = new_line_no.saturating_sub(leading);
        let mut old_count = 0usize;
        let mut new_count = 0usize;
        let mut lines = Vec::with_capacity(end - start);
        for op in &ops[start..end] {
            match op.kind {
                OpKind::Equal => {
                    lines.push(format!(" {}", op.line));
                    old_count += 1;
                    new_count += 1;
                }
                OpKind::Delete => {
                    lines.push(format!("-{}", op.line));
                    old_count += 1;
                }
                OpKind::Insert => {
                    lines.push(format!("+{}", op.line));
                    new_count += 1;
                }
            }
        }

        hunks.push(Hunk {
            index: hunks.len(),
            old_start: old_start.max(1),
            old_lines: old_count,
            new_start: new_start.max(1),
            new_lines: new_count,
            lines,
        });

        // Advance the line counters past everything this hunk consumed.
        for op in &ops[cursor..end] {
            if op.kind != OpKind::Insert {
                old_line_no += 1;
            }
            if op.kind != OpKind::Delete {
                new_line_no += 1;
            }
        }
        cursor = end;
    }

    hunks
}

/// Rebuild the file with only `accepted_indices` applied, leaving every other hunk as it was in
/// `old_content`.
///
/// Accepting all of them reproduces the full proposal; accepting none reproduces the original
/// exactly, trailing newline and all.
pub fn apply_selected_hunks(
    old_content: &str,
    new_content: &str,
    accepted_indices: &[usize],
) -> Option<String> {
    let (old_lines, old_trailing) = split_lines(old_content);
    let (new_lines, new_trailing) = split_lines(new_content);
    let ops = diff_lines(&old_lines, &new_lines, DIFF_BAIL)?;
    let hunks = hunks_of(&ops);

    // Which hunk owns each original line, so a changed op can be traced back to the choice the
    // user made about it. Insertions carry no original line of their own, so they take the hunk
    // spanning the position they sit at.
    let mut owner_by_old_line: HashMap<usize, usize> = HashMap::new();
    for hunk in &hunks {
        for line in hunk.old_start..=hunk.old_start + hunk.old_lines {
            owner_by_old_line.entry(line).or_insert(hunk.index);
        }
    }

    let mut result: Vec<&str> = Vec::new();
    let mut old_line_no = 1usize;
    for op in &ops {
        let keep = owner_by_old_line
            .get(&old_line_no)
            .is_some_and(|owner| accepted_indices.contains(owner));
        match op.kind {
            OpKind::Equal => {
                result.push(op.line);
                old_line_no += 1;
            }
            OpKind::Delete => {
                // Rejecting the hunk means the original line stays.
                if !keep {
                    result.push(op.line);
                }
                old_line_no += 1;
            }
            OpKind::Insert => {
                if keep {
                    result.push(op.line);
                }
            }
        }
    }

    // The trailing newline follows whichever side supplied the last line.
    let trailing = if accepted_indices.is_empty() {
        old_trailing
    } else {
        new_trailing
    };
    Some(join_lines(&result, trailing))
}

/// Rebuild the file keeping only `accepted`, with every other region left as it is in
/// `old_content`.
///
/// Ranges must not overlap, which is what a review surface's own change list gives; they may come
/// in any order. Overlapping ranges, or ranges that start past the end of a side, give `None`:
/// refuse to guess.
pub fn apply_accepted_ranges(
    old_content: &str,
    new_content: &str,
    accepted: &[AcceptedRange],
) -> Option<String> {
    let (old_lines, old_trailing) = split_lines(old_content);
    let (new_lines, new_trailing) = split_lines(new_content);

    let mut sorted = accepted.to_vec();
    sorted.sort_by_key(|range| range.old_start);
    let mut result: Vec<&str> = Vec::new();
    let mut old_cursor = 0usize;

    for range in &sorted {
        if range.old_start < old_cursor {
            return None; // overlapping - refuse to guess
        }
        if range.old_start > old_lines.len() {
            return None;
        }
        if range.new_start > new_lines.len() {
            return None;
        }

        // Everything before this accepted region stays as it is on disk.
        result.extend_from_slice(slice(&old_lines, old_cursor, range.old_start));
        // The region itself takes the proposed lines.
        result.extend_from_slice(slice(&new_lines, range.new_start, range.new_end));
        old_cursor = range.old_end;
    }

    result.extend_from_slice(slice(&old_lines, old_cursor, old_lines.len()));

    // The trailing newline follows the proposal only when the last line came from it; otherwise
    // the original decides.
    let ends_with_proposal = sorted
        .last()
        .is_some_and(|last| last.old_end >= old_lines.len());
    let trailing = if ends_with_proposal {
        new_trailing
    } else {
        old_trailing
    };
    Some(join_lines(&result, trailing))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(n: usize) -> Vec<usize> {
        (0..n).collect()
    }

    fn numbered(prefix: &str, count: usize) -> String {
        (0..count)
            .map(|i| format!("{prefix} {i}"))
            .collect::<Vec<_>>()
            .join("\n")
            + "\n"
    }

    mod compute {
        use super::*;

        #[test]
        fn finds_nothing_to_review_when_the_two_sides_match() {
            assert_eq!(compute_hunks("same\n", "same\n"), Some(vec![]));
        }

        #[test]
        fn splits_changes_that_are_far_apart_into_separate_hunks() {
            let before = numbered("line", 40);
            let after = before
                .replace("line 2\n", "CHANGED 2\n")
                .replace("line 30\n", "CHANGED 30\n");
            assert_eq!(compute_hunks(&before, &after).unwrap().len(), 2);
        }

        #[test]
        fn keeps_changes_that_sit_close_together_in_one_hunk() {
            // Two edits a line apart cannot sensibly be accepted separately, and offering them
            // as two choices invites a state the user did not mean.
            let hunks = compute_hunks("a\nb\nc\nd\ne\n", "A\nb\nC\nd\ne\n").unwrap();
            assert_eq!(hunks.len(), 1);
        }

        #[test]
        fn reports_line_numbers_a_reviewer_can_locate() {
            let before = numbered("line", 20);
            let after = before.replace("line 10\n", "CHANGED\n");
            let hunks = compute_hunks(&before, &after).unwrap();
            // Line 11 (1-based) changed, so the hunk starts three lines of context earlier.
            assert_eq!(hunks[0].old_start, 8);
            assert!(hunks[0].lines.contains(&"-line 10".to_owned()));
            assert!(hunks[0].lines.contains(&"+CHANGED".to_owned()));
        }

        #[test]
        fn handles_a_file_created_from_nothing() {
            let hunks = compute_hunks("", "first\nsecond\n").unwrap();
            assert_eq!(hunks.len(), 1);
            assert_eq!(hunks[0].lines, ["+first", "+second"]);
        }

        #[test]
        fn counts_the_lines_of_each_side_and_starts_the_proposed_side_where_it_begins() {
            let before = numbered("line", 20);
            let after = before.replace("line 10\n", "CHANGED\nEXTRA\n");
            let [hunk] = compute_hunks(&before, &after).unwrap().try_into().unwrap();
            assert_eq!((hunk.old_start, hunk.old_lines), (8, 7));
            assert_eq!((hunk.new_start, hunk.new_lines), (8, 8));
            assert_eq!(hunk.index, 0);
        }

        #[test]
        fn gives_up_on_a_diff_too_large_to_split() {
            let ops = diff_lines(&["a"; 3], &["b"; 3], 8);
            assert!(ops.is_none());
            assert!(diff_lines(&["a"; 3], &["b"; 3], 16).is_some());
        }

        #[test]
        fn serializes_with_the_names_the_webview_reads() {
            let hunks = compute_hunks("a\n", "b\n").unwrap();
            let json = serde_json::to_value(&hunks[0]).unwrap();
            assert_eq!(
                json,
                serde_json::json!({
                    "index": 0, "oldStart": 1, "oldLines": 1, "newStart": 1, "newLines": 1,
                    "lines": ["-a", "+b"]
                })
            );
        }
    }

    mod selected {
        use super::*;

        fn before() -> String {
            numbered("line", 40)
        }

        fn after() -> String {
            before()
                .replace("line 2\n", "CHANGED 2\n")
                .replace("line 30\n", "CHANGED 30\n")
        }

        #[test]
        fn accepting_every_hunk_reproduces_the_proposal_exactly() {
            let hunks = compute_hunks(&before(), &after()).unwrap();
            assert_eq!(
                apply_selected_hunks(&before(), &after(), &all(hunks.len())).unwrap(),
                after()
            );
        }

        #[test]
        fn accepting_no_hunk_leaves_the_original_untouched() {
            assert_eq!(
                apply_selected_hunks(&before(), &after(), &[]).unwrap(),
                before()
            );
        }

        #[test]
        fn accepting_one_hunk_applies_that_change_and_no_other() {
            let out = apply_selected_hunks(&before(), &after(), &[0]).unwrap();
            assert!(out.contains("CHANGED 2"));
            assert!(!out.contains("CHANGED 30"));
            assert!(out.contains("line 30"));
        }

        #[test]
        fn accepting_the_other_hunk_applies_only_that_one() {
            let out = apply_selected_hunks(&before(), &after(), &[1]).unwrap();
            assert!(!out.contains("CHANGED 2\n"));
            assert!(out.contains("line 2\n"));
            assert!(out.contains("CHANGED 30"));
        }

        #[test]
        fn round_trips_a_pure_deletion() {
            let (src, dst) = ("keep\ndrop\nkeep2\n", "keep\nkeep2\n");
            let hunks = compute_hunks(src, dst).unwrap();
            assert_eq!(
                apply_selected_hunks(src, dst, &all(hunks.len())).unwrap(),
                dst
            );
            assert_eq!(apply_selected_hunks(src, dst, &[]).unwrap(), src);
        }

        #[test]
        fn round_trips_a_pure_insertion() {
            let (src, dst) = ("a\nb\n", "a\nmiddle\nb\n");
            let hunks = compute_hunks(src, dst).unwrap();
            assert_eq!(
                apply_selected_hunks(src, dst, &all(hunks.len())).unwrap(),
                dst
            );
            assert_eq!(apply_selected_hunks(src, dst, &[]).unwrap(), src);
        }

        #[test]
        fn preserves_a_file_that_ends_without_a_newline() {
            let (src, dst) = ("a\nb", "a\nB");
            let hunks = compute_hunks(src, dst).unwrap();
            assert_eq!(
                apply_selected_hunks(src, dst, &all(hunks.len())).unwrap(),
                dst
            );
            assert_eq!(apply_selected_hunks(src, dst, &[]).unwrap(), src);
        }

        #[test]
        fn round_trips_a_new_file() {
            assert_eq!(
                apply_selected_hunks("", "fresh\n", &[0]).unwrap(),
                "fresh\n"
            );
            assert_eq!(apply_selected_hunks("", "fresh\n", &[]).unwrap(), "");
        }

        #[test]
        fn round_trips_three_separated_changes_in_every_combination() {
            let src = (0..60)
                .map(|i| format!("l{i}"))
                .collect::<Vec<_>>()
                .join("\n")
                + "\n";
            let dst = src
                .replace("l5\n", "X5\n")
                .replace("l25\n", "X25\n")
                .replace("l45\n", "X45\n");
            let hunks = compute_hunks(&src, &dst).unwrap();
            assert_eq!(hunks.len(), 3);

            // Every subset must produce exactly the changes it names and no others.
            for mask in 0..8usize {
                let picked: Vec<usize> = (0..3).filter(|i| mask & (1 << i) != 0).collect();
                let out = apply_selected_hunks(&src, &dst, &picked).unwrap();
                for (i, marker) in [(0, "X5\n"), (1, "X25\n"), (2, "X45\n")] {
                    assert_eq!(out.contains(marker), picked.contains(&i), "mask {mask}");
                }
            }
        }
    }

    mod ranges {
        use super::*;

        const SRC: &str = "a\nb\nc\nd\ne\n";
        const DST: &str = "A\nb\nC\nd\nE\n";

        // Line 0, 2 and 4 each changed, as three separate one-line ranges.
        const R0: AcceptedRange = AcceptedRange {
            old_start: 0,
            old_end: 1,
            new_start: 0,
            new_end: 1,
        };
        const R1: AcceptedRange = AcceptedRange {
            old_start: 2,
            old_end: 3,
            new_start: 2,
            new_end: 3,
        };
        const R2: AcceptedRange = AcceptedRange {
            old_start: 4,
            old_end: 5,
            new_start: 4,
            new_end: 5,
        };

        #[test]
        fn accepting_every_range_reproduces_the_proposal() {
            assert_eq!(apply_accepted_ranges(SRC, DST, &[R0, R1, R2]).unwrap(), DST);
        }

        #[test]
        fn accepting_none_leaves_the_original_untouched() {
            assert_eq!(apply_accepted_ranges(SRC, DST, &[]).unwrap(), SRC);
        }

        #[test]
        fn accepting_one_takes_that_line_and_no_other() {
            assert_eq!(
                apply_accepted_ranges(SRC, DST, &[R1]).unwrap(),
                "a\nb\nC\nd\ne\n"
            );
        }

        #[test]
        fn accepting_a_subset_keeps_the_rest_as_it_is_on_disk() {
            assert_eq!(
                apply_accepted_ranges(SRC, DST, &[R0, R2]).unwrap(),
                "A\nb\nc\nd\nE\n"
            );
        }

        #[test]
        fn handles_ranges_given_out_of_order() {
            assert_eq!(
                apply_accepted_ranges(SRC, DST, &[R2, R0]).unwrap(),
                "A\nb\nc\nd\nE\n"
            );
        }

        #[test]
        fn refuses_overlapping_ranges_rather_than_guessing() {
            let overlapping = [
                AcceptedRange {
                    old_start: 0,
                    old_end: 3,
                    new_start: 0,
                    new_end: 3,
                },
                AcceptedRange {
                    old_start: 1,
                    old_end: 4,
                    new_start: 1,
                    new_end: 4,
                },
            ];
            assert_eq!(apply_accepted_ranges(SRC, DST, &overlapping), None);
        }

        #[test]
        fn refuses_a_range_that_starts_past_the_end_of_a_side() {
            let past_old = AcceptedRange {
                old_start: 9,
                old_end: 10,
                new_start: 0,
                new_end: 1,
            };
            assert_eq!(apply_accepted_ranges(SRC, DST, &[past_old]), None);
            let past_new = AcceptedRange {
                old_start: 0,
                old_end: 1,
                new_start: 9,
                new_end: 10,
            };
            assert_eq!(apply_accepted_ranges(SRC, DST, &[past_new]), None);
        }

        #[test]
        fn handles_a_replacement_that_changes_line_count() {
            let before = "keep\nold1\nold2\ntail\n";
            let after = "keep\nnew1\nnew2\nnew3\ntail\n";
            let range = AcceptedRange {
                old_start: 1,
                old_end: 3,
                new_start: 1,
                new_end: 4,
            };
            assert_eq!(
                apply_accepted_ranges(before, after, &[range]).unwrap(),
                after
            );
            assert_eq!(apply_accepted_ranges(before, after, &[]).unwrap(), before);
        }

        #[test]
        fn preserves_a_file_that_ends_without_a_newline() {
            let (before, after) = ("a\nb", "a\nB");
            let range = AcceptedRange {
                old_start: 1,
                old_end: 2,
                new_start: 1,
                new_end: 2,
            };
            assert_eq!(
                apply_accepted_ranges(before, after, &[range]).unwrap(),
                after
            );
            assert_eq!(apply_accepted_ranges(before, after, &[]).unwrap(), before);
        }
    }

    mod wire {
        use super::*;
        use serde_json::json;

        #[test]
        fn a_range_off_the_wire_needs_all_four_whole_numbers() {
            let good = json!({ "oldStart": 0, "oldEnd": 1, "newStart": 2, "newEnd": 3 });
            assert_eq!(
                AcceptedRange::from_json(&good),
                Some(AcceptedRange {
                    old_start: 0,
                    old_end: 1,
                    new_start: 2,
                    new_end: 3
                })
            );
            for bad in [
                json!(null),
                json!("x"),
                json!({ "oldStart": "x" }),
                json!({ "oldStart": 1 }),
                json!({ "oldStart": 0, "oldEnd": 1, "newStart": 2, "newEnd": 3.5 }),
                json!({ "oldStart": -1, "oldEnd": 1, "newStart": 2, "newEnd": 3 }),
            ] {
                assert_eq!(AcceptedRange::from_json(&bad), None, "{bad}");
            }
            // A whole number written with a fraction part is still whole.
            let float = json!({ "oldStart": 0.0, "oldEnd": 1.0, "newStart": 2.0, "newEnd": 3.0 });
            assert!(AcceptedRange::from_json(&float).is_some());
        }

        #[test]
        fn a_hunk_is_a_range_counted_from_zero() {
            let hunk = Hunk {
                index: 0,
                old_start: 8,
                old_lines: 7,
                new_start: 8,
                new_lines: 8,
                lines: vec![],
            };
            assert_eq!(
                hunk_to_accepted_range(&hunk),
                AcceptedRange {
                    old_start: 7,
                    old_end: 14,
                    new_start: 7,
                    new_end: 15
                }
            );
        }

        #[test]
        fn the_first_changed_line_skips_the_context_a_hunk_begins_with() {
            let before = numbered("line", 20);
            let after = before.replace("line 10\n", "CHANGED\n");
            let hunk = compute_hunks(&before, &after).unwrap().remove(0);
            // The hunk starts at line 8 with three lines of context.
            assert_eq!(first_changed_line(&hunk), 11);
            let only_deletes = Hunk {
                lines: vec!["-gone".into()],
                ..hunk
            };
            assert_eq!(first_changed_line(&only_deletes), only_deletes.new_start);
        }
    }
}
