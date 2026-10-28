//! Telling a declined hunk from a rewritten one (#359).
//!
//! Ports `backend/src/core/features/declinedHunks.ts` and its tests.
//!
//! Both leave the applied text differing from what the model proposed, and the diff between the
//! two reads the same either way. They mean opposite things, though: a decline says the reviewer
//! wants the file left as it was, while a rewrite says they want something else written. Told only
//! "the user edited this", the assistant reads a declined hunk as work that went missing and
//! proposes it again, which makes the reviewer refuse the same change twice.
//!
//! The accepted ranges are what separates them. Declining removes a region from that list; typing
//! does not. So a proposed change whose lines no accepted range covers is one the reviewer turned
//! down. Counting hunks against ranges does not work (the backend and a review surface split a
//! change differently), and reading the applied text alone does not either (a declined line and a
//! line typed back to its original value come out identical).

use super::hunks::{split_lines, AcceptedRange};

/// Whether the reviewer left any proposed change out by NOT accepting it.
pub fn declined_anything(old_content: &str, new_content: &str, accepted: &[AcceptedRange]) -> bool {
    let (original, _) = split_lines(old_content);
    let (proposed, _) = split_lines(new_content);

    // A proposal that added or removed lines shifts everything after it, so line numbers on the
    // two sides no longer name the same place. Falling back to "not a decline" keeps the wording
    // that was there before this existed, which is wrong only in the direction that says less
    // rather than more.
    if proposed.len() != original.len() {
        return false;
    }

    original
        .iter()
        .zip(&proposed)
        .enumerate()
        .any(|(line, (before, after))| before != after && !covered_by(accepted, line))
}

/// Whether any accepted range spans `line`, counted on the proposed side.
fn covered_by(accepted: &[AcceptedRange], line: usize) -> bool {
    accepted
        .iter()
        .any(|range| line >= range.new_start && line < range.new_end)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn original() -> String {
        [
            "const FREE_SHIPPING_THRESHOLD = 50000;",
            "const BULK_DISCOUNT_COUNT = 10;",
            "const BULK_DISCOUNT_RATE = 0.1;",
        ]
        .join("\n")
            + "\n"
    }

    fn proposed() -> String {
        [
            "const FREE_SHIPPING_THRESHOLD = 30000;",
            "const BULK_DISCOUNT_COUNT = 10;",
            "const BULK_DISCOUNT_RATE = 0.15;",
        ]
        .join("\n")
            + "\n"
    }

    /// The threshold on line 1, as the reviewer's answer would name it.
    const THRESHOLD: AcceptedRange = AcceptedRange {
        old_start: 0,
        old_end: 1,
        new_start: 0,
        new_end: 1,
    };
    /// The discount rate on line 3.
    const RATE: AcceptedRange = AcceptedRange {
        old_start: 2,
        old_end: 3,
        new_start: 2,
        new_end: 3,
    };

    #[test]
    fn sees_a_decline_when_a_proposed_change_was_left_out_of_the_accepted_ranges() {
        // The reported case: one hunk kept, one turned down.
        assert!(declined_anything(&original(), &proposed(), &[RATE]));
    }

    #[test]
    fn sees_no_decline_when_every_proposed_change_was_accepted() {
        assert!(!declined_anything(
            &original(),
            &proposed(),
            &[THRESHOLD, RATE]
        ));
    }

    #[test]
    fn sees_a_decline_when_every_hunk_was_turned_down() {
        assert!(declined_anything(&original(), &proposed(), &[]));
    }

    #[test]
    fn sees_no_decline_when_the_reviewer_typed_a_value_back_to_the_original() {
        // The case that caught the previous attempt: the reviewer accepted both hunks and then
        // typed one of them back to its original value. Nothing was declined, and calling it one
        // would tell the assistant not to propose a change the reviewer never refused.
        assert!(!declined_anything(
            &original(),
            &proposed(),
            &[THRESHOLD, RATE]
        ));
    }

    #[test]
    fn ignores_lines_the_proposal_did_not_change() {
        // A line the proposal never touched needs no accepted range covering it. Without this the
        // answer would be true for every partial approval of any file, since most lines are
        // unchanged and uncovered.
        assert!(!declined_anything(&original(), &original(), &[]));
    }

    #[test]
    fn declines_to_judge_when_the_proposal_changed_the_line_count() {
        // Adding or removing lines shifts every line after it, so a line number no longer names
        // the same place on both sides.
        let longer = original() + "const EXTRA = 1;\n";
        assert!(!declined_anything(&original(), &longer, &[]));
    }

    #[test]
    fn treats_a_multi_line_range_as_covering_every_line_in_it() {
        // A range spanning several lines covers all of them, so a multi-line hunk accepted as one
        // is not read as a partial decline.
        let everything = AcceptedRange {
            old_start: 0,
            old_end: 3,
            new_start: 0,
            new_end: 3,
        };
        assert!(!declined_anything(&original(), &proposed(), &[everything]));
    }
}
