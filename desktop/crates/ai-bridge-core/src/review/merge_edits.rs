//! Carry the reviewer's typing across a rebuilt proposal (#359).
//!
//! Ports `backend/src/shared/mergeEdits.ts` and its tests.
//!
//! When the file moves on disk and the review is refreshed, the backend restates the proposal
//! against current content. That is a change to the ORIGINAL side. Anything the reviewer typed
//! lives on the PROPOSED side. They are different axes, so unless they land on the same line there
//! is no reason to lose one to save the other - dropping the typing wholesale was measured in QA:
//! an edit from `CLAUDE` to `CLAUDE22` vanished on Refresh with nothing said about it.
//!
//! Merged per line, three ways:
//!
//! * the reviewer did not touch it: the new proposal wins;
//! * only the reviewer changed it: their text wins;
//! * both changed it: a conflict; the caller is told and the new proposal wins, because it is the
//!   one stated against content that exists.
//!
//! Line-based rather than character-based on purpose. A line is the unit the review already speaks
//! in - hunks, ranges and the editor's own change events are all lines - and a finer merge would
//! invent resolutions no one can check against what is on screen.

use super::hunks::{join_lines, split_lines};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergedEdits {
    /// The proposed side to seed the refreshed review with.
    pub contents: String,
    /// 1-based lines where both sides changed, so the reviewer's text was dropped.
    pub conflicts: Vec<usize>,
    /// Whether any of the reviewer's typing survived into `contents`.
    pub carried: bool,
}

/// Merge `edited` onto `next_proposal`, using `previous_proposal` as the base that says which side
/// changed what.
///
/// All three are the PROPOSED side at different moments: what Claude first proposed, what the
/// reviewer made of it, and what Claude proposes now that the file has moved.
pub fn merge_edits(previous_proposal: &str, edited: &str, next_proposal: &str) -> MergedEdits {
    // Nothing was typed, so there is nothing to carry and no conflict to report.
    if edited == previous_proposal {
        return MergedEdits {
            contents: next_proposal.to_owned(),
            conflicts: Vec::new(),
            carried: false,
        };
    }

    let (before, _) = split_lines(previous_proposal);
    let (mine, _) = split_lines(edited);
    let (next, _) = split_lines(next_proposal);

    // A merge only makes sense while the lines still correspond.
    //
    // Typing that adds or removes lines shifts every line after it, and so does a rebuilt
    // proposal; with both shifted there is no honest way to say which of my line 40 matches which
    // of its line 40. Rather than guess, the new proposal is taken whole and the whole edit is
    // reported as conflicting, so the reviewer is told rather than quietly overruled.
    if mine.len() != before.len() || next.len() != before.len() {
        return MergedEdits {
            contents: next_proposal.to_owned(),
            conflicts: changed_lines(&before, &mine),
            carried: false,
        };
    }

    let mut merged: Vec<&str> = Vec::with_capacity(before.len());
    let mut conflicts = Vec::new();
    let mut carried = false;

    for (i, ((base, typed), proposed)) in before.iter().zip(&mine).zip(&next).enumerate() {
        let i_changed_it = typed != base;
        let it_changed_too = proposed != base;

        if i_changed_it && it_changed_too && typed != proposed {
            // Both sides rewrote this line differently. The new proposal wins because it is the
            // one stated against content that actually exists, and the reviewer is told which
            // line they lost.
            merged.push(proposed);
            conflicts.push(i + 1);
            continue;
        }

        if i_changed_it {
            merged.push(typed);
            carried = true;
            continue;
        }

        merged.push(proposed);
    }

    MergedEdits {
        contents: join_lines(&merged, previous_proposal.ends_with('\n')),
        conflicts,
        carried,
    }
}

/// 1-based line numbers where `b` differs from `a`, for reporting a loss.
fn changed_lines(a: &[&str], b: &[&str]) -> Vec<usize> {
    (0..a.len().max(b.len()))
        .filter(|&i| a.get(i) != b.get(i))
        .map(|i| i + 1)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(parts: &[&str]) -> String {
        parts.join("\n") + "\n"
    }

    #[test]
    fn takes_the_new_proposal_when_nothing_was_typed() {
        let before = lines(&["a", "b", "c"]);
        let next = lines(&["a", "B", "c"]);
        assert_eq!(
            merge_edits(&before, &before, &next),
            MergedEdits {
                contents: next,
                conflicts: vec![],
                carried: false
            }
        );
    }

    #[test]
    fn keeps_typing_on_lines_the_rebuild_did_not_touch() {
        // The QA case: the reviewer typed on one line, the rebuild changed another.
        let before = lines(&["a", "CLAUDE", "c"]);
        let typed = lines(&["a", "CLAUDE22", "c"]);
        let next = lines(&["A", "CLAUDE", "c"]);

        let result = merge_edits(&before, &typed, &next);

        assert_eq!(result.contents, lines(&["A", "CLAUDE22", "c"]));
        assert!(result.conflicts.is_empty());
        assert!(result.carried);
    }

    #[test]
    fn reports_a_conflict_when_both_sides_rewrote_the_same_line() {
        let before = lines(&["a", "x", "c"]);
        let typed = lines(&["a", "MINE", "c"]);
        let next = lines(&["a", "THEIRS", "c"]);

        let result = merge_edits(&before, &typed, &next);

        // The new proposal wins: it is the one stated against content that exists.
        assert_eq!(result.contents, lines(&["a", "THEIRS", "c"]));
        assert_eq!(result.conflicts, [2]);
    }

    #[test]
    fn is_not_a_conflict_when_both_arrived_at_the_same_text() {
        let before = lines(&["a", "x", "c"]);
        let same = lines(&["a", "SAME", "c"]);

        let result = merge_edits(&before, &same, &same);

        assert_eq!(result.contents, same);
        assert!(result.conflicts.is_empty());
    }

    #[test]
    fn carries_several_edits_at_once() {
        let before = lines(&["a", "b", "c", "d"]);
        let typed = lines(&["a", "B!", "c", "D!"]);
        let next = lines(&["A", "b", "c", "d"]);

        let result = merge_edits(&before, &typed, &next);

        assert_eq!(result.contents, lines(&["A", "B!", "c", "D!"]));
        assert!(result.carried);
    }

    #[test]
    fn gives_up_on_the_merge_when_the_typing_changed_the_line_count() {
        // Every line after an insertion has moved, so "my line 3" and "its line 3" are no longer
        // the same line. Guessing there would put text somewhere the reviewer never looked.
        let before = lines(&["a", "b", "c"]);
        let typed = lines(&["a", "b", "EXTRA", "c"]);
        let next = lines(&["A", "b", "c"]);

        let result = merge_edits(&before, &typed, &next);

        assert_eq!(result.contents, next);
        assert!(!result.carried);
        // Reported rather than dropped in silence, which is the whole point.
        assert!(!result.conflicts.is_empty());
        assert_eq!(result.conflicts, [3, 4]);
    }

    #[test]
    fn gives_up_when_the_rebuild_changed_the_line_count() {
        let before = lines(&["a", "b", "c"]);
        let typed = lines(&["a", "B!", "c"]);
        let next = lines(&["a", "b", "c", "extra"]);

        let result = merge_edits(&before, &typed, &next);

        assert_eq!(result.contents, next);
        assert!(!result.carried);
    }

    #[test]
    fn preserves_a_missing_trailing_newline() {
        assert_eq!(merge_edits("a\nb", "a\nB!", "A\nb").contents, "A\nB!");
    }

    #[test]
    fn handles_an_empty_proposal_without_inventing_a_line() {
        assert_eq!(merge_edits("", "", "new\n").contents, "new\n");
    }
}
