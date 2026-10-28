//! Guard a pending review against the file moving underneath it (#359).
//!
//! Ports `backend/src/core/features/reviewBase.ts` and its tests.
//!
//! A review is built once, from the file as it was when `can_use_tool` arrived, and then waits for a
//! human. Meanwhile the file is still live: the user edits it in their editor, another session
//! writes it, a rebase lands. Nothing re-read it, so approving wrote the old snapshot back over
//! whatever had arrived - a 1090-line file came back as the single line that had been proposed,
//! taking uncommitted work with it.
//!
//! So the stored `old_content` is treated as a claim about disk that expires. It is checked when the
//! file watch reports a change ([`super::base_watch`]), and again at the moment of approval, because
//! a watcher can miss and the approval must not.
//!
//! The check is by content, not mtime: a save that rewrites identical bytes is not a change worth
//! interrupting a review for, and mtime moves for reasons that have nothing to do with content (a
//! checkout that restores the same text, a tool rewriting a file in place).

use super::hunks::{compute_hunks, AcceptedRange};
use super::preview::StoredPreview;
use super::Reviews;
use crate::host::{ReviewBaseChange, ReviewBaseNotice};
use crate::protocol::{Envelope, MessageType};
use serde_json::{Map, Value};

/// How the file on disk now compares to the content a review was built from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BaseComparison {
    Unchanged,
    /// Disk moved. `overlaps_accepted` says whether it moved under a region the reviewer accepted:
    /// when it did, both sides claim the same lines, and nothing here can tell which one the user
    /// meant to keep; when it did not, the proposal can be restated against current content without
    /// any decision changing meaning.
    Changed {
        current_content: String,
        overlaps_accepted: bool,
    },
    /// The file could not be read at all (deleted, or permissions changed). Not a conflict to
    /// resolve - there is no content to restate the proposal against.
    Unreadable,
}

/// Read `file_path` as it is now, or `None` when it cannot be read.
///
/// A missing file is `None` rather than an empty string: for a Write creating a new file the
/// preview's own base is `""`, and conflating "not there" with "there and empty" would report a
/// change on every such review.
pub async fn read_current_content(file_path: &str) -> Option<String> {
    tokio::fs::read(file_path)
        .await
        .ok()
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

/// Whether the file still matches what a review was built from (`old_content` of `file_path`), and
/// if not, whether the difference lands on a region the reviewer accepted.
///
/// `accepted` is the reviewer's selection when there is one. Leave it out while the review is still
/// open - before any decision, every changed region is worth reporting, and treating that as "no
/// overlap" would let a conflicting change pass unmentioned until approval.
pub async fn compare_review_base(
    file_path: &str,
    old_content: &str,
    accepted: Option<&[AcceptedRange]>,
) -> BaseComparison {
    let Some(current) = read_current_content(file_path).await else {
        // A new file (base '') that still does not exist has not changed. Not finding a file whose
        // base has content is a real loss of the base.
        return if old_content.is_empty() {
            BaseComparison::Unchanged
        } else {
            BaseComparison::Unreadable
        };
    };

    if current == old_content {
        return BaseComparison::Unchanged;
    }

    let overlaps_accepted = overlaps_accepted_regions(old_content, &current, accepted);
    BaseComparison::Changed {
        current_content: current,
        overlaps_accepted,
    }
}

/// Whether the disk change touches lines the reviewer chose to keep.
///
/// With no selection yet, every change counts as overlapping: the reviewer has not ruled anything
/// out, so the change may land under whatever they go on to accept. Reporting it is the honest
/// default - the alternative is staying quiet about a change and then discovering the conflict at
/// approval.
///
/// Line numbers are compared on the OLD side, which both the accepted ranges and the disk diff are
/// stated against - that shared origin is what makes them comparable at all. The proposed side has
/// its own numbering and cannot be lined up with disk without re-deriving the whole change.
pub fn overlaps_accepted_regions(
    base: &str,
    current: &str,
    accepted: Option<&[AcceptedRange]>,
) -> bool {
    let accepted = match accepted {
        Some(accepted) if !accepted.is_empty() => accepted,
        _ => return true,
    };

    // Too large to split: we cannot say where it changed, so we cannot say it missed the accepted
    // regions.
    let Some(hunks) = compute_hunks(base, current) else {
        return true;
    };

    hunks.iter().any(|hunk| {
        // Hunk line numbers are 1-based inclusive; AcceptedRange is 0-based half-open. Convert the
        // hunk to the range's frame before comparing - mixing the two silently shifts every
        // comparison by one line.
        let hunk_start = hunk.old_start.saturating_sub(1);
        let hunk_end = hunk_start + hunk.old_lines;
        accepted
            .iter()
            .any(|range| range.old_start < hunk_end && hunk_start < range.old_end)
    })
}

impl Reviews {
    /// The one gate every approval passes through before it is answered (#359).
    ///
    /// Returns `true` when the answer must NOT go out, having already told the review surface why.
    /// Returns `false` when the file still matches and the caller may answer normally.
    ///
    /// Shared rather than copied because there are two approval paths - the review's own Confirm
    /// (`RESOLVE_DIFF`) and the chat prompt's Yes (`TOOL_RESPONSE`) - and the second was where the
    /// reporter actually pressed. A check written into one of them is not a fix; it is a fix for
    /// whichever button the next reporter happens not to press.
    ///
    /// The caller must NOT have consumed the preview before calling this: a held approval has to
    /// stay answerable, and an entry already taken leaves the buttons live with nothing behind them.
    pub async fn hold_approval_if_base_moved(
        &self,
        tool_use_id: &str,
        preview: &StoredPreview,
        accepted: Option<&[AcceptedRange]>,
    ) -> bool {
        let (reason, overlaps_accepted) =
            match compare_review_base(&preview.file_path, &preview.old_content, accepted).await {
                BaseComparison::Unchanged => return false,
                BaseComparison::Unreadable => (ReviewBaseChange::Unreadable, true),
                BaseComparison::Changed {
                    overlaps_accepted, ..
                } => (ReviewBaseChange::Changed, overlaps_accepted),
            };

        // Sent to every window, not to the session's subscribers.
        //
        // The review can be drawn in a window that never subscribed to the session: a review
        // window fetches the change by tool_use_id and answers by it, and never asks for the
        // session. Addressing the session therefore reached the chat and missed the window
        // actually showing the review.
        //
        // Broadcasting is safe because the payload is addressed: every listener filters on its own
        // tool_use_id, so a window with a different review (or none) ignores it.
        self.announce_base_changed(ReviewBaseNotice {
            tool_use_id: tool_use_id.to_owned(),
            file_path: preview.file_path.clone(),
            reason,
            overlaps_accepted,
            // Marks this as the gate rather than the early warning, so the surface can say the
            // approval was held rather than only flagging a change.
            blocked_approval: true,
        });

        tracing::warn!(
            tool_use_id,
            file_path = %preview.file_path,
            "approval HELD: the file changed since the review was built"
        );
        true
    }

    /// Tell the review surface (`REVIEW_BASE_CHANGED`, to every window) and then the host that the
    /// file under a review moved. The host is told without being waited for: a host that cannot show
    /// it must not hold up the hold itself, which is what protects the file.
    pub(super) fn announce_base_changed(&self, notice: ReviewBaseNotice) {
        self.broadcast(
            MessageType::REVIEW_BASE_CHANGED,
            base_changed_payload(&notice),
        );
        let host = std::sync::Arc::clone(&self.host);
        tokio::spawn(async move {
            if let Err(error) = host.notify_review_base_changed(notice).await {
                tracing::warn!(%error, "could not tell the host its review base moved");
            }
        });
    }

    /// `connections.broadcastToAll(type, payload)`
    pub(super) fn broadcast(&self, kind: MessageType, payload: Map<String, Value>) {
        if let Err(error) = self.sink.broadcast(Envelope::broadcast(kind, payload)) {
            tracing::warn!(%error, "could not broadcast a message");
        }
    }
}

/// The `REVIEW_BASE_CHANGED` payload the review surfaces filter by `toolUseId`.
pub(super) fn base_changed_payload(notice: &ReviewBaseNotice) -> Map<String, Value> {
    let mut payload = Map::new();
    payload.insert("toolUseId".into(), notice.tool_use_id.clone().into());
    payload.insert("filePath".into(), notice.file_path.clone().into());
    // Told apart so the surface can say which one happened: a conflicting edit is a decision for the
    // user, an unreadable file is not.
    payload.insert(
        "reason".into(),
        match notice.reason {
            ReviewBaseChange::Unreadable => "unreadable",
            ReviewBaseChange::NoLongerApplies => "no-longer-applies",
            ReviewBaseChange::Changed => "changed",
        }
        .into(),
    );
    payload.insert("overlapsAccepted".into(), notice.overlaps_accepted.into());
    payload.insert("blockedApproval".into(), notice.blocked_approval.into());
    payload
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(n: usize) -> String {
        (1..=n)
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\n")
            + "\n"
    }

    fn file(dir: &tempfile::TempDir, name: &str, content: &str) -> String {
        let path = dir.path().join(name);
        std::fs::write(&path, content).unwrap();
        path.to_string_lossy().into_owned()
    }

    fn range(old_start: usize, old_end: usize) -> AcceptedRange {
        AcceptedRange {
            old_start,
            old_end,
            new_start: old_start,
            new_end: old_end,
        }
    }

    mod comparing {
        use super::*;

        #[tokio::test]
        async fn reports_unchanged_when_the_file_still_matches_the_base() {
            let dir = tempfile::tempdir().unwrap();
            let path = file(&dir, "a.txt", &lines(10));
            assert_eq!(
                compare_review_base(&path, &lines(10), None).await,
                BaseComparison::Unchanged
            );
        }

        #[tokio::test]
        async fn reports_the_359_case_disk_moved_while_the_review_waited() {
            let dir = tempfile::tempdir().unwrap();
            let base = lines(1090);
            let path = file(
                &dir,
                "big.php",
                &base.replace("line 900\n", "line 900 USER WIP\n"),
            );

            let BaseComparison::Changed {
                current_content, ..
            } = compare_review_base(&path, &base, None).await
            else {
                panic!("the file moved");
            };
            assert!(current_content.contains("USER WIP"));
        }

        #[tokio::test]
        async fn treats_a_still_absent_file_as_unchanged_for_a_write_creating_it() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir
                .path()
                .join("not-created-yet.txt")
                .to_string_lossy()
                .into_owned();
            assert_eq!(
                compare_review_base(&path, "", None).await,
                BaseComparison::Unchanged
            );
        }

        #[tokio::test]
        async fn reports_unreadable_when_a_file_that_had_content_is_gone() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir
                .path()
                .join("deleted.txt")
                .to_string_lossy()
                .into_owned();
            assert_eq!(
                compare_review_base(&path, &lines(3), None).await,
                BaseComparison::Unreadable
            );
        }

        #[tokio::test]
        async fn flags_no_overlap_when_the_disk_change_misses_every_accepted_region() {
            let dir = tempfile::tempdir().unwrap();
            let base = lines(100);
            // Reviewer kept lines 0..5. The user edited line 90, far away.
            let path = file(
                &dir,
                "x.txt",
                &base.replace("line 90\n", "line 90 EDITED\n"),
            );

            let result = compare_review_base(&path, &base, Some(&[range(0, 5)])).await;

            assert!(matches!(
                result,
                BaseComparison::Changed {
                    overlaps_accepted: false,
                    ..
                }
            ));
        }

        #[tokio::test]
        async fn flags_overlap_when_the_disk_change_lands_inside_an_accepted_region() {
            let dir = tempfile::tempdir().unwrap();
            let base = lines(100);
            let path = file(&dir, "y.txt", &base.replace("line 3\n", "line 3 EDITED\n"));

            let result = compare_review_base(&path, &base, Some(&[range(0, 5)])).await;

            assert!(matches!(
                result,
                BaseComparison::Changed {
                    overlaps_accepted: true,
                    ..
                }
            ));
        }
    }

    mod overlap {
        use super::*;

        #[test]
        fn treats_an_absent_selection_as_overlapping_so_nothing_passes_unmentioned() {
            let base = lines(100);
            let current = base.replace("line 50\n", "line 50 EDITED\n");
            assert!(overlaps_accepted_regions(&base, &current, None));
        }

        #[test]
        fn treats_an_empty_selection_as_overlapping() {
            let base = lines(100);
            let current = base.replace("line 50\n", "line 50 EDITED\n");
            assert!(overlaps_accepted_regions(&base, &current, Some(&[])));
        }

        #[test]
        fn returns_false_when_identical_content_produces_no_hunks() {
            let base = lines(100);
            assert!(!overlaps_accepted_regions(
                &base,
                &base,
                Some(&[range(0, 5)])
            ));
        }

        #[test]
        fn detects_an_edit_exactly_on_the_boundary_line_of_an_accepted_range() {
            // Range covers old lines [10, 20) 0-based, i.e. "line 11".."line 20".
            let base = lines(100);
            let accepted = [range(10, 20)];

            let inside_edge = base.replace("line 11\n", "line 11 EDITED\n");
            assert!(overlaps_accepted_regions(
                &base,
                &inside_edge,
                Some(&accepted)
            ));

            let last_inside = base.replace("line 20\n", "line 20 EDITED\n");
            assert!(overlaps_accepted_regions(
                &base,
                &last_inside,
                Some(&accepted)
            ));
        }

        #[test]
        fn a_change_just_outside_the_range_is_not_an_overlap() {
            // The hunk carries three lines of context either side, and the comparison is against
            // the hunk's own span: a change two hundred lines away cannot touch the range.
            let base = lines(300);
            let far = base.replace("line 250\n", "line 250 EDITED\n");
            assert!(!overlaps_accepted_regions(
                &base,
                &far,
                Some(&[range(10, 20)])
            ));
        }
    }

    mod reading {
        use super::*;

        #[tokio::test]
        async fn returns_none_rather_than_failing_for_a_missing_file() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("nope.txt").to_string_lossy().into_owned();
            assert_eq!(read_current_content(&path).await, None);
        }

        #[tokio::test]
        async fn returns_the_file_content_when_it_can_be_read() {
            let dir = tempfile::tempdir().unwrap();
            let path = file(&dir, "ok.txt", "hello\n");
            assert_eq!(
                read_current_content(&path).await.as_deref(),
                Some("hello\n")
            );
        }
    }

    mod payload {
        use super::*;

        #[test]
        fn is_what_the_review_surfaces_filter_by_their_tool_use_id() {
            let notice = ReviewBaseNotice {
                tool_use_id: "toolu_1".into(),
                file_path: "/tmp/a.txt".into(),
                reason: ReviewBaseChange::Unreadable,
                overlaps_accepted: true,
                blocked_approval: true,
            };
            assert_eq!(
                Value::Object(base_changed_payload(&notice)).to_string(),
                r#"{"toolUseId":"toolu_1","filePath":"/tmp/a.txt","reason":"unreadable","overlapsAccepted":true,"blockedApproval":true}"#
            );
        }
    }
}
