//! Carry a reviewer's typing across a refreshed review (#359).
//!
//! Ports `backend/src/core/features/carryEditAcrossRefresh.ts` and its tests.
//!
//! The in-app review does this in the webview, where the typing is already in React state. A host
//! that draws the review itself (the JetBrains plugin's Swing diff, in the Node backend) has no
//! equivalent: the reviewer's text lives in a document only the host can read, so it travels with
//! the refresh request and the merge happens here. Same merge either way - [`merge_edits`] is
//! shared - because a reviewer should not lose different things depending on which diff they
//! happened to be looking at.

use super::merge_edits::merge_edits;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CarriedEdit {
    /// The proposed side to redraw the review with.
    pub new_content: String,
    /// 1-based lines where both sides changed, so the reviewer's text was dropped.
    pub conflicts: Vec<usize>,
}

/// Merge `edited_proposal` onto `rebuilt_proposal`.
///
/// `proposal_before_refresh` is the base that says which side changed what: the proposal the
/// reviewer was typing over, read before the rebuild replaced it.
///
/// Returns `rebuilt_proposal` untouched when there is nothing to carry - no typing, or no base to
/// judge it against. Absent arguments are the ordinary case, not an error: most refreshes happen on
/// a review nobody typed into.
pub fn carry_edit_across_refresh(
    proposal_before_refresh: Option<&str>,
    edited_proposal: Option<&str>,
    rebuilt_proposal: &str,
) -> CarriedEdit {
    let (Some(edited), Some(before)) = (edited_proposal, proposal_before_refresh) else {
        return CarriedEdit {
            new_content: rebuilt_proposal.to_owned(),
            conflicts: Vec::new(),
        };
    };
    let merged = merge_edits(before, edited, rebuilt_proposal);
    CarriedEdit {
        new_content: merged.contents,
        conflicts: merged.conflicts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BEFORE: &str = "line 1\nline 5 CLAUDE\nline 9\n";

    #[test]
    fn keeps_typing_that_does_not_collide_with_the_rebuilt_proposal() {
        // The reported case: the reviewer typed on line 2, the disk change landed on line 1.
        // Nothing overlaps, so nothing should be lost.
        let edited = "line 1\nline 5 CLAUDE22\nline 9\n";
        let rebuilt = "line 1 EDITED ON DISK\nline 5 CLAUDE\nline 9\n";

        let carried = carry_edit_across_refresh(Some(BEFORE), Some(edited), rebuilt);

        assert_eq!(
            carried.new_content,
            "line 1 EDITED ON DISK\nline 5 CLAUDE22\nline 9\n"
        );
        assert!(carried.conflicts.is_empty());
    }

    #[test]
    fn reports_the_line_when_both_sides_changed_it() {
        // Both sides rewrote the same line. The rebuilt proposal wins, because it is the one
        // stated against content that exists - but the loss is reported so it can be said out
        // loud rather than happening silently.
        let edited = "line 1\nline 5 MINE\nline 9\n";
        let rebuilt = "line 1\nline 5 THEIRS\nline 9\n";

        let carried = carry_edit_across_refresh(Some(BEFORE), Some(edited), rebuilt);

        assert_eq!(carried.new_content, rebuilt);
        assert_eq!(carried.conflicts, [2]);
    }

    #[test]
    fn leaves_the_rebuilt_proposal_alone_when_nothing_was_typed() {
        let rebuilt = "line 1 EDITED ON DISK\nline 5 CLAUDE\nline 9\n";

        let carried = carry_edit_across_refresh(Some(BEFORE), Some(BEFORE), rebuilt);

        assert_eq!(carried.new_content, rebuilt);
        assert!(carried.conflicts.is_empty());
    }

    #[test]
    fn passes_the_rebuilt_proposal_through_when_there_is_no_edit_to_carry() {
        // Both absences are ordinary, not errors: a review nobody typed into sends no edit, and
        // one the host could not read back sends none either. Neither may turn a refresh into a
        // no-op.
        let rebuilt = "line 1 EDITED ON DISK\nline 5 CLAUDE\nline 9\n";

        assert_eq!(
            carry_edit_across_refresh(Some(BEFORE), None, rebuilt).new_content,
            rebuilt
        );
        assert_eq!(
            carry_edit_across_refresh(None, Some("anything"), rebuilt).new_content,
            rebuilt
        );
    }
}
