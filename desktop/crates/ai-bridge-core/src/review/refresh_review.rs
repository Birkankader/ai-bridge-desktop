//! Restate a pending review against the file as it is on disk now (#359).
//!
//! Ports `backend/src/core/features/refreshReview.ts`, `refreshOutcomeNotice.ts`, the host-refresh
//! half of `server.ts` (the `REFRESH_DIFF_PREVIEW` notification from the IDE) and their tests.
//!
//! The reviewer's problem when the base moves is not that they must start over - it is that the
//! proposal in front of them describes a file that no longer exists. So the proposal is recomputed
//! from current content, and the review carries on.
//!
//! What survives a refresh, and what cannot:
//!
//! * Hunk decisions do NOT carry across. They address line numbers on a base that just changed, so
//!   re-applying them would point at moved lines. The surface resets them and the reviewer picks
//!   again against what is really there. Silently re-applying stale picks is exactly the class of
//!   bug this file exists to end.
//! * A typed-over proposal cannot be carried either, for the same reason and more sharply: it is
//!   text written against lines that may no longer exist. It is handed back to the surface so it
//!   can keep showing it rather than discard the reviewer's work - deciding what to do with it is
//!   theirs.
//!
//! Re-deriving the proposal is what makes an approval afterwards safe: the tool input the CLI
//! receives is then stated against content that is actually on disk, so `old_string` matches and a
//! Write carries the current file.

use super::carry_edit::carry_edit_across_refresh;
use super::hunks::compute_hunks;
use super::preview::{PreviewStore, StoredPreview};
use super::proposed_edit::compute_proposed_content;
use super::review_base::read_current_content;
use super::Reviews;
use crate::host::{ReviewBaseChange, ReviewBaseNotice, ReviewRedraw};
use std::sync::Arc;

/// Why a proposal cannot be restated against the current file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unrebuildable {
    /// An Edit whose `old_string` the user has since deleted is the ordinary case: there is no
    /// honest diff to draw, and guessing one would be worse than saying so. So is a proposal that
    /// now matches the file, since there is no change left to review or approve.
    NoLongerApplies,
    /// The file the proposal stood on can no longer be read.
    Unreadable,
}

impl Unrebuildable {
    /// The `reason` of the acknowledgement.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NoLongerApplies => "no-longer-applies",
            Self::Unreadable => "unreadable",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum RefreshOutcome {
    /// Rebuilt: the preview is stated against current disk and is safe to approve.
    Refreshed(Arc<StoredPreview>),
    /// Already current - nothing moved since the review was built.
    Unchanged(Arc<StoredPreview>),
    /// The proposal cannot be restated against the current file.
    Unrebuildable(Unrebuildable),
    /// No such pending review - already answered, or never previewed.
    Unknown,
}

impl RefreshOutcome {
    /// The `outcome` of the `REFRESH_DIFF_PREVIEW` acknowledgement.
    pub fn status(&self) -> &'static str {
        match self {
            Self::Refreshed(_) => "refreshed",
            Self::Unchanged(_) => "unchanged",
            Self::Unrebuildable(_) => "unrebuildable",
            Self::Unknown => "unknown",
        }
    }

    pub fn reason(&self) -> Option<&'static str> {
        match self {
            Self::Unrebuildable(reason) => Some(reason.as_str()),
            _ => None,
        }
    }

    pub fn preview(&self) -> Option<&Arc<StoredPreview>> {
        match self {
            Self::Refreshed(preview) | Self::Unchanged(preview) => Some(preview),
            _ => None,
        }
    }
}

/// Rebuild the review for `tool_use_id` from disk.
///
/// Reads the file itself rather than taking content from the caller: the point is to be stated
/// against what is really there, and content that travelled through a client is content that could
/// be stale again by arrival.
pub async fn refresh_review_against_disk(
    store: &PreviewStore,
    tool_use_id: &str,
) -> RefreshOutcome {
    let Some(preview) = store.peek(tool_use_id) else {
        return RefreshOutcome::Unknown;
    };

    let Some(current) = read_current_content(&preview.file_path).await else {
        // A Write creating a file that still does not exist has base '' and is already current.
        // Anything else that cannot be read has lost the ground the proposal stood on.
        return if preview.old_content.is_empty() {
            RefreshOutcome::Unchanged(preview)
        } else {
            RefreshOutcome::Unrebuildable(Unrebuildable::Unreadable)
        };
    };

    if current == preview.old_content {
        return RefreshOutcome::Unchanged(preview);
    }

    let Some(proposed) =
        compute_proposed_content(&preview.tool_name, &preview.input, Some(&current))
    else {
        return RefreshOutcome::Unrebuildable(Unrebuildable::NoLongerApplies);
    };

    // A proposal that now matches the file is a no-op: whatever Claude wanted has already arrived
    // by another route. Treated as unrebuildable rather than refreshed, because there is no change
    // left to review or approve.
    if proposed == current {
        return RefreshOutcome::Unrebuildable(Unrebuildable::NoLongerApplies);
    }

    let hunks = compute_hunks(&current, &proposed).unwrap_or_default();
    match store.update_base(tool_use_id, current, proposed, hunks) {
        Some(updated) => RefreshOutcome::Refreshed(updated),
        None => RefreshOutcome::Unknown,
    }
}

/// What to tell a host that draws the review itself after a refresh it asked for.
///
/// Three answers, and the difference matters because the reviewer's next move differs:
///
/// * rebuilt: redraw the review; they decide again against current content;
/// * unrebuildable: restate the banner; there is nothing to rebuild, so the only ways out are
///   Reject or asking Claude again;
/// * nothing: already current or already answered; the screen is right.
///
/// Leaving the unrebuildable case silent was a dead end: the banner still said "Refresh to see the
/// current file and decide again", Refresh kept doing nothing visible, and the approval stayed held.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefreshNotice {
    /// Redraw the review with this proposed side.
    Redraw {
        file_path: String,
        old_content: String,
        new_content: String,
    },
    /// Leave the diff alone; say why it cannot be rebuilt.
    Banner { reason: Unrebuildable },
    /// Say nothing.
    None,
}

/// Decide from `outcome` what the host should be told.
///
/// `merged_proposal` is the proposed side after the reviewer's typing has been carried across, which
/// is what a redraw should show - not the raw rebuild.
pub fn refresh_outcome_notice(outcome: &RefreshOutcome, merged_proposal: &str) -> RefreshNotice {
    match outcome {
        RefreshOutcome::Refreshed(preview) => RefreshNotice::Redraw {
            file_path: preview.file_path.clone(),
            old_content: preview.old_content.clone(),
            new_content: merged_proposal.to_owned(),
        },
        RefreshOutcome::Unrebuildable(reason) => RefreshNotice::Banner { reason: *reason },
        // 'unchanged': the screen already shows the current file. 'unknown': the request has been
        // answered, so there is no review left to speak to.
        RefreshOutcome::Unchanged(_) | RefreshOutcome::Unknown => RefreshNotice::None,
    }
}

impl Reviews {
    /// Rebuild the review for `tool_use_id` from disk (`REFRESH_DIFF_PREVIEW`).
    pub async fn refresh_review(&self, tool_use_id: &str) -> RefreshOutcome {
        refresh_review_against_disk(&self.store, tool_use_id).await
    }

    /// A refresh asked for by a host that draws the review itself (the `REFRESH_DIFF_PREVIEW`
    /// notification of the IDE in the Node backend). The webview's own review asks with a plain
    /// request and merges the reviewer's typing itself; a host cannot answer with data, so the
    /// rebuilt change goes back as a [`crate::Host::redraw_review`] call and the typing travels with
    /// the request in `edited_proposal`.
    ///
    /// Both the redraw and the banner are no-ops on the desktop host, which draws no review of its
    /// own; the contract is kept so that a host that does can be written without touching this.
    pub async fn refresh_for_host(
        &self,
        tool_use_id: &str,
        edited_proposal: Option<&str>,
    ) -> RefreshOutcome {
        // Read before the rebuild replaces it: the merge needs the proposal the typing was made
        // against, not the one about to take its place.
        let proposal_before_refresh = self
            .store
            .peek(tool_use_id)
            .map(|preview| preview.new_content.clone());
        let outcome = self.refresh_review(tool_use_id).await;
        tracing::info!(tool_use_id, outcome = outcome.status(), "host refresh");

        // Carry the reviewer's typing across, the same way the webview does (#359).
        //
        // A refresh restates the ORIGINAL side; typing lives on the PROPOSED one. Different axes,
        // so unless both changed the same line there is nothing to choose between - and replacing
        // the proposed side wholesale threw the typing away with nothing said about it.
        //
        // Only meaningful when there is a rebuild to carry it onto; the other outcomes leave the
        // diff as it is, typing included.
        let mut merged_proposal = String::new();
        if let RefreshOutcome::Refreshed(rebuilt) = &outcome {
            let carried = carry_edit_across_refresh(
                proposal_before_refresh.as_deref(),
                edited_proposal,
                &rebuilt.new_content,
            );
            if !carried.conflicts.is_empty() {
                tracing::info!(
                    tool_use_id,
                    lines = ?carried.conflicts,
                    "host refresh kept the rebuilt proposal where both sides had changed a line"
                );
            }
            merged_proposal = carried.new_content;
        }

        match refresh_outcome_notice(&outcome, &merged_proposal) {
            RefreshNotice::Redraw {
                file_path,
                old_content,
                new_content,
            } => {
                let redraw = ReviewRedraw {
                    tool_use_id: tool_use_id.to_owned(),
                    file_path,
                    old_content,
                    new_content,
                };
                if let Err(error) = self.host.redraw_review(redraw).await {
                    tracing::warn!(%error, "could not redraw the review");
                }
            }
            RefreshNotice::Banner { reason } => {
                if let Some(preview) = self.store.peek(tool_use_id) {
                    let notice = ReviewBaseNotice {
                        tool_use_id: tool_use_id.to_owned(),
                        file_path: preview.file_path.clone(),
                        reason: match reason {
                            Unrebuildable::Unreadable => ReviewBaseChange::Unreadable,
                            Unrebuildable::NoLongerApplies => ReviewBaseChange::NoLongerApplies,
                        },
                        // The disk change is what made it unrebuildable, so it is over the
                        // proposal by definition.
                        overlaps_accepted: true,
                        // Nothing was refused just now; this is the refresh answering.
                        blocked_approval: false,
                    };
                    if let Err(error) = self.host.notify_review_base_changed(notice).await {
                        tracing::warn!(%error, "could not restate the review banner");
                    }
                }
            }
            RefreshNotice::None => {}
        }
        outcome
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::test_support::Rig;
    use serde_json::{json, Map, Value};

    fn lines(n: usize) -> String {
        (1..=n)
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\n")
            + "\n"
    }

    /// The reported file-edit request, with its base as of when it arrived.
    fn remember(
        rig: &Rig,
        tool_use_id: &str,
        name: &str,
        base: &str,
        proposal: &str,
        tool_name: &str,
    ) -> String {
        let path = rig.write(name, base);
        let input: Map<String, Value> = if tool_name == "Write" {
            json!({ "file_path": path, "content": proposal })
        } else {
            json!({ "file_path": path, "old_string": "line 5\n", "new_string": "line 5 CHANGED\n" })
        }
        .as_object()
        .cloned()
        .unwrap();
        rig.reviews.store().remember(
            tool_use_id,
            StoredPreview {
                file_path: path.clone(),
                old_content: base.into(),
                new_content: proposal.into(),
                hunks: compute_hunks(base, proposal).unwrap_or_default(),
                input,
                tool_name: tool_name.into(),
                session_id: Some("sess-1".into()),
                control_request_id: Some("ctrl-1".into()),
            },
        );
        path
    }

    mod refreshing {
        use super::*;

        #[tokio::test]
        async fn restates_a_write_against_the_current_file() {
            let rig = Rig::new();
            let base = lines(20);
            let path = remember(&rig, "t-refresh", "w.txt", &base, "REPLACED\n", "Write");
            std::fs::write(&path, base.replace("line 15\n", "line 15 USER WIP\n")).unwrap();

            let RefreshOutcome::Refreshed(preview) = rig.reviews.refresh_review("t-refresh").await
            else {
                panic!("the base moved");
            };

            // The base is now what is really on disk, WIP and all.
            assert!(preview.old_content.contains("USER WIP"));
            assert_eq!(preview.new_content, "REPLACED\n");
            // And the stored entry is the restated one, with its hunks recomputed.
            let stored = rig.reviews.store().peek("t-refresh").unwrap();
            assert!(stored.old_content.contains("USER WIP"));
            assert!(!stored.hunks.is_empty());
        }

        #[tokio::test]
        async fn reports_an_edit_that_no_longer_applies_rather_than_guessing() {
            let rig = Rig::new();
            let base = lines(20);
            let path = remember(
                &rig,
                "t-edit",
                "e.txt",
                &base,
                &base.replace("line 5\n", "line 5 CHANGED\n"),
                "Edit",
            );
            // The line the Edit targets is gone.
            std::fs::write(&path, base.replace("line 5\n", "something else entirely\n")).unwrap();

            let outcome = rig.reviews.refresh_review("t-edit").await;

            assert_eq!(
                outcome,
                RefreshOutcome::Unrebuildable(Unrebuildable::NoLongerApplies)
            );
            assert_eq!(outcome.status(), "unrebuildable");
            assert_eq!(outcome.reason(), Some("no-longer-applies"));
        }

        #[tokio::test]
        async fn reports_unchanged_when_nothing_moved() {
            let rig = Rig::new();
            let base = lines(10);
            remember(&rig, "t-same", "u.txt", &base, "ONE\n", "Write");

            let outcome = rig.reviews.refresh_review("t-same").await;

            assert_eq!(outcome.status(), "unchanged");
            assert!(outcome.preview().is_some());
        }

        #[tokio::test]
        async fn reports_unknown_for_a_review_that_was_already_answered() {
            let rig = Rig::new();
            let outcome = rig.reviews.refresh_review("never-existed").await;
            assert_eq!(outcome, RefreshOutcome::Unknown);
            assert!(outcome.preview().is_none());
        }

        #[tokio::test]
        async fn reports_unreadable_when_the_file_the_proposal_stood_on_is_gone() {
            let rig = Rig::new();
            let path = remember(&rig, "t-gone", "g.txt", &lines(5), "ONE\n", "Write");
            std::fs::remove_file(path).unwrap();

            let outcome = rig.reviews.refresh_review("t-gone").await;
            assert_eq!(outcome.reason(), Some("unreadable"));
        }

        #[tokio::test]
        async fn a_write_creating_a_file_that_still_does_not_exist_is_already_current() {
            let rig = Rig::new();
            let path = rig.path("fresh.txt");
            rig.reviews.store().remember(
                "t-new",
                StoredPreview {
                    file_path: path,
                    old_content: String::new(),
                    new_content: "fresh\n".into(),
                    hunks: vec![],
                    input: json!({ "content": "fresh\n" })
                        .as_object()
                        .cloned()
                        .unwrap(),
                    tool_name: "Write".into(),
                    session_id: None,
                    control_request_id: None,
                },
            );
            assert_eq!(
                rig.reviews.refresh_review("t-new").await.status(),
                "unchanged"
            );
        }

        #[tokio::test]
        async fn a_proposal_that_already_arrived_by_another_route_is_not_a_change_to_review() {
            let rig = Rig::new();
            let base = lines(5);
            let path = remember(&rig, "t-arrived", "a.txt", &base, "SAME\n", "Write");
            std::fs::write(&path, "SAME\n").unwrap();

            let outcome = rig.reviews.refresh_review("t-arrived").await;

            assert_eq!(
                outcome,
                RefreshOutcome::Unrebuildable(Unrebuildable::NoLongerApplies)
            );
        }
    }

    mod notice {
        use super::*;

        fn preview() -> Arc<StoredPreview> {
            Arc::new(StoredPreview {
                file_path: "/tmp/index_js.php".into(),
                old_content: "line 1\nline 5 on disk\n".into(),
                new_content: "line 1\nline 5 CLAUDE\n".into(),
                hunks: vec![],
                input: Map::new(),
                tool_name: "Edit".into(),
                session_id: None,
                control_request_id: None,
            })
        }

        #[test]
        fn redraws_with_the_merged_proposal_not_the_raw_rebuild() {
            let notice = refresh_outcome_notice(
                &RefreshOutcome::Refreshed(preview()),
                "line 1\nline 5 CLAUDE22\n",
            );

            assert_eq!(
                notice,
                RefreshNotice::Redraw {
                    file_path: "/tmp/index_js.php".into(),
                    old_content: "line 1\nline 5 on disk\n".into(),
                    // The reviewer's typing, which is the whole point of merging first.
                    new_content: "line 1\nline 5 CLAUDE22\n".into(),
                }
            );
        }

        #[test]
        fn asks_for_a_banner_when_the_edit_no_longer_fits_the_file() {
            // The reported dead end. Saying nothing here is what left the reviewer with a banner
            // that asked them to do something that could not work.
            let notice = refresh_outcome_notice(
                &RefreshOutcome::Unrebuildable(Unrebuildable::NoLongerApplies),
                "",
            );
            assert_eq!(
                notice,
                RefreshNotice::Banner {
                    reason: Unrebuildable::NoLongerApplies
                }
            );
        }

        #[test]
        fn keeps_unreadable_distinct_from_no_longer_applies() {
            // Telling someone their file cannot be read when it is perfectly readable sends them
            // looking for a problem that does not exist.
            let notice = refresh_outcome_notice(
                &RefreshOutcome::Unrebuildable(Unrebuildable::Unreadable),
                "",
            );
            assert_eq!(
                notice,
                RefreshNotice::Banner {
                    reason: Unrebuildable::Unreadable
                }
            );
        }

        #[test]
        fn says_nothing_when_the_review_is_already_current() {
            assert_eq!(
                refresh_outcome_notice(&RefreshOutcome::Unchanged(preview()), ""),
                RefreshNotice::None
            );
        }

        #[test]
        fn says_nothing_about_a_review_that_no_longer_exists() {
            assert_eq!(
                refresh_outcome_notice(&RefreshOutcome::Unknown, ""),
                RefreshNotice::None
            );
        }
    }

    // A refresh asked for by a host that draws the review itself: the rebuild, the reviewer's typing
    // carried across it, and what the host is told.
    mod for_a_host {
        use super::*;

        fn base() -> String {
            "line 1\nline 5 CLAUDE\nline 9\n".to_owned()
        }

        /// An Edit of the first line of `base()`, as it was proposed when the review was built.
        fn remember_write(rig: &Rig, id: &str) -> String {
            let path = rig.write("carry.txt", &base());
            rig.reviews.store().remember(
                id,
                StoredPreview {
                    file_path: path.clone(),
                    old_content: base(),
                    new_content: "line 1 PROPOSED\nline 5 CLAUDE\nline 9\n".into(),
                    hunks: vec![],
                    input: json!({ "file_path": path, "old_string": "line 1\n",
                        "new_string": "line 1 PROPOSED\n" })
                    .as_object()
                    .cloned()
                    .unwrap(),
                    tool_name: "Edit".into(),
                    session_id: Some("sess-1".into()),
                    control_request_id: Some("ctrl-1".into()),
                },
            );
            path
        }

        #[tokio::test]
        async fn carries_the_reviewer_s_typing_across_the_rebuild_and_redraws_with_it() {
            let rig = Rig::new();
            let path = remember_write(&rig, "t-carry");
            // The file moved on line 3 while the reviewer typed over line 2 of the proposal: the
            // two edits land on different axes of the same review.
            std::fs::write(&path, "line 1\nline 5 CLAUDE\nline 9 ON DISK\n").unwrap();
            let typed = "line 1 PROPOSED\nline 5 CLAUDE22\nline 9\n";

            let outcome = rig.reviews.refresh_for_host("t-carry", Some(typed)).await;

            assert_eq!(outcome.status(), "refreshed");
            let redraws = rig.host.redraws();
            assert_eq!(redraws.len(), 1);
            assert_eq!(redraws[0].tool_use_id, "t-carry");
            assert_eq!(redraws[0].file_path, path);
            // The base is the file as it is now...
            assert_eq!(
                redraws[0].old_content,
                "line 1\nline 5 CLAUDE\nline 9 ON DISK\n"
            );
            // ...and the proposal is the rebuilt one with the reviewer's line kept.
            assert_eq!(
                redraws[0].new_content,
                "line 1 PROPOSED\nline 5 CLAUDE22\nline 9 ON DISK\n"
            );
        }

        #[tokio::test]
        async fn draws_the_rebuilt_proposal_alone_when_nothing_was_typed() {
            let rig = Rig::new();
            let path = remember_write(&rig, "t-plain");
            std::fs::write(&path, "line 1\nline 5 CLAUDE\nline 9 ON DISK\n").unwrap();

            rig.reviews.refresh_for_host("t-plain", None).await;

            assert_eq!(
                rig.host.redraws()[0].new_content,
                "line 1 PROPOSED\nline 5 CLAUDE\nline 9 ON DISK\n"
            );
        }

        #[tokio::test]
        async fn restates_the_banner_when_the_proposal_cannot_be_rebuilt() {
            let rig = Rig::new();
            let path = remember_write(&rig, "t-banner");
            // The line the Edit targets is gone.
            std::fs::write(&path, "something\nentirely\ndifferent\n").unwrap();

            let outcome = rig.reviews.refresh_for_host("t-banner", None).await;

            assert_eq!(outcome.reason(), Some("no-longer-applies"));
            assert!(rig.host.redraws().is_empty());
            let notices = rig.host.notices();
            assert_eq!(notices.len(), 1);
            assert_eq!(notices[0].reason, ReviewBaseChange::NoLongerApplies);
            // The disk change is what made it unrebuildable, so it is over the proposal by
            // definition; nothing was refused just now.
            assert!(notices[0].overlaps_accepted);
            assert!(!notices[0].blocked_approval);
        }

        #[tokio::test]
        async fn tells_the_host_nothing_when_the_review_is_current_or_gone() {
            let rig = Rig::new();
            remember_write(&rig, "t-current");

            rig.reviews
                .refresh_for_host("t-current", Some("anything"))
                .await;
            rig.reviews.refresh_for_host("t-gone", None).await;

            assert!(rig.host.redraws().is_empty());
            assert!(rig.host.notices().is_empty());
        }
    }
}
