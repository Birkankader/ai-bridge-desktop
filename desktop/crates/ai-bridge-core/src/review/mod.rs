//! The review side (R2b of ADR section 9.2): the diff preview of a proposed edit, partial (hunk
//! level) approval, the gate that holds an approval when the file changed underneath it, refreshing
//! a review, and the edited-file tracker.
//!
//! | Module | Ports (`backend/src/...`) |
//! |---|---|
//! | [`hunks`] | `core/features/hunks.ts`, `shared/hunk.ts` |
//! | [`proposed_edit`] | `core/features/proposedEdit.ts` |
//! | [`preview`] | `core/features/diffPreview.ts` (the store and `resolveDiffPreview`) |
//! | [`partial_approval`] | `core/features/partialApproval.ts` |
//! | [`declined_hunks`] | `core/features/declinedHunks.ts` |
//! | [`edited_proposal_notice`] | `core/features/editedProposalNotice.ts` |
//! | [`resolve`] | `core/features/resolveDiff.ts` |
//! | [`review_base`] | `core/features/reviewBase.ts` (the gate) |
//! | [`base_watch`] | `core/features/reviewBaseWatch.ts` |
//! | [`refresh_review`] | `core/features/refreshReview.ts`, `refreshOutcomeNotice.ts`, the host refresh of `server.ts` |
//! | [`carry_edit`], [`merge_edits`] | `core/features/carryEditAcrossRefresh.ts`, `shared/mergeEdits.ts` |
//! | [`edited_files`] | `core/features/editedFileTracker.ts` |
//! | [`permission_rules`] | `shared/permission-rules.ts` |
//! | [`surface`] | `shared/diff-surface.ts` (`ReviewTarget`; gone with the plugin, last at `e74c71a`) |
//! | [`Reviews::prepare_permission_review`] | `core/claude-process.ts` `preparePermissionReview` |
//!
//! The message handlers (`OPEN_DIFF`, `GET_DIFF_PREVIEW`, `RESOLVE_DIFF`, `REFRESH_DIFF_PREVIEW`) are
//! in `handlers/review.rs`; the session driver calls in from the sites it left for them
//! (`chat/stream.rs`, `handlers/chat.rs`).
//!
//! # Where the Node module-level state went
//!
//! `diffPreview.ts` kept the pending previews in a module-level `Map`, and `reviewBaseWatch.ts` its
//! watches in another. Here both belong to [`Reviews`], one per session driver, so two apps in one
//! process (the tests) never share a review.
//!
//! # What the review needs of its surroundings
//!
//! * the **host** ([`crate::Host`]): `watch_file` for the early warning, `close_diff_window` once a
//!   review is settled, and the three IDE-shaped calls (`refresh_files`, `notify_review_base_changed`,
//!   `redraw_review`), which are genuine no-ops on the desktop;
//! * the **sink**: `REVIEW_BASE_CHANGED` goes to every window, because the window drawing a review
//!   may never have subscribed to the session;
//! * the **session registry**: `PERMISSION_RESOLVED` goes to the windows of the review's session;
//! * the **session driver** ([`ReviewLink`]): to write the `control_response` to the CLI and to hold
//!   a notice for Claude until its turn ends.

pub mod base_watch;
pub mod carry_edit;
pub mod declined_hunks;
pub mod edited_files;
pub mod edited_proposal_notice;
pub mod hunks;
pub mod link;
pub mod merge_edits;
pub mod partial_approval;
pub mod permission_rules;
pub mod preview;
pub mod proposed_edit;
pub mod refresh_review;
pub mod resolve;
pub mod review_base;
pub mod surface;

#[cfg(test)]
pub(crate) mod test_support;

pub use base_watch::BaseWatches;
pub use edited_files::EditedFileTracker;
pub use hunks::{AcceptedRange, Hunk};
pub use link::ReviewLink;
pub use preview::{PreviewStore, StoredPreview};
pub use refresh_review::{RefreshOutcome, Unrebuildable};
pub use resolve::{parse_resolve_diff_params, ResolveDiffOutcome, ResolveDiffParams};
pub use surface::ReviewTarget;

use crate::host::Host;
use crate::router::Sink;
use crate::sessions::LiveSessions;
use serde_json::{Map, Value};
use std::sync::{Arc, Weak};

/// What a `can_use_tool` request for a tool gives the review: the proposal to store.
#[derive(Debug, Clone)]
pub struct PermissionReview {
    pub session_id: String,
    /// The session's working directory. Not read by the store (nothing resolves a relative path
    /// against it, in Node either): the CLI's file tools take absolute paths.
    pub working_dir: Option<String>,
    pub tool_name: String,
    pub tool_input: Map<String, Value>,
    pub tool_use_id: Option<String>,
    pub control_request_id: String,
}

/// The reviews of one app: the previews waiting for an answer, and the watches that tell an open
/// review its file moved.
pub struct Reviews {
    store: Arc<PreviewStore>,
    watches: Arc<BaseWatches>,
    host: Arc<dyn Host>,
    sink: Arc<dyn Sink>,
    sessions: Arc<LiveSessions>,
}

impl Reviews {
    pub fn new(host: Arc<dyn Host>, sink: Arc<dyn Sink>, sessions: Arc<LiveSessions>) -> Arc<Self> {
        let store = Arc::new(PreviewStore::new());
        let watches = BaseWatches::new(Arc::clone(&store), Arc::clone(&sink), Arc::clone(&host));
        // Release the watch as soon as the review it belongs to is answered. Registered here rather
        // than called from the store so the dependency points one way: the watches know about
        // previews, previews know nothing about watching. (Weak: the store outlives nothing, and a
        // strong reference would make the two keep each other alive.)
        let released: Weak<BaseWatches> = Arc::downgrade(&watches);
        store.on_consumed(move |tool_use_id| {
            if let Some(watches) = released.upgrade() {
                watches.stop(tool_use_id);
            }
        });
        Arc::new(Self {
            store,
            watches,
            host,
            sink,
            sessions,
        })
    }

    /// The previews waiting for an answer.
    pub fn store(&self) -> &Arc<PreviewStore> {
        &self.store
    }

    /// The watches on the files under review.
    pub fn watches(&self) -> &Arc<BaseWatches> {
        &self.watches
    }

    /// Read a preview without consuming it (`peekPreview`).
    pub fn peek_preview(&self, tool_use_id: &str) -> Option<Arc<StoredPreview>> {
        self.store.peek(tool_use_id)
    }

    /// Consume a preview: its question is settled, so its watch goes with it (`takePreview`).
    pub fn take_preview(&self, tool_use_id: &str) -> Option<Arc<StoredPreview>> {
        self.store.take(tool_use_id)
    }

    /// Close the review window of a settled request, whichever way it was answered - from the
    /// sheet, the chat prompt, or the CLI giving up (`closeDiffTabForPermission`).
    ///
    /// Never fails and never holds up the caller: the decision has already been made and sent, so
    /// a window we cannot close must not take the answer down with it. An unknown id is a no-op on
    /// the host. (The IDE's viewer used to close itself, on the click, before anyone knew whether
    /// the answer would go out - which is why a held approval took the review off screen while its
    /// question was still open, #359; it is closed from here, on the paths that really respond.)
    pub fn close_review_window(&self, tool_use_id: &str) {
        let host = Arc::clone(&self.host);
        let tool_use_id = tool_use_id.to_owned();
        tokio::spawn(async move {
            if let Err(error) = host.close_diff_window(&tool_use_id).await {
                tracing::warn!(%error, "could not close the review window");
            }
        });
    }

    /// Store the proposed change for review, so the answer can name hunks rather than ship file
    /// contents back: what gets written is then the text that was diffed, not something
    /// reassembled from what a viewer rendered.
    ///
    /// Stored whatever the `diffSurface` setting says. It decides WHERE the change is reviewed (the
    /// webview asks for every review it wants on screen, unprompted ones included), not whether it
    /// is: skipping the entry would leave that reviewer with nothing to look at. This function only
    /// stores; it opens no surface. Opening one was once done here as well, which made this the
    /// second place that decided which surface draws a review - and one edit ended up reviewed on
    /// two of them at once (#359). `OPEN_DIFF` alone answers where a review goes.
    ///
    /// The permission prompt does not wait for it, and works without it: an edit that has no stored
    /// preview is answered like any other request.
    pub async fn prepare_permission_review(&self, review: PermissionReview) {
        let Some(resolved) =
            preview::resolve_diff_preview(&review.tool_name, &review.tool_input).await
        else {
            return;
        };

        // Hold the change backend-side so an answer can name hunks rather than ship file contents
        // back. Only a request that can be answered by id can be reviewed by id.
        let Some(tool_use_id) = review.tool_use_id.filter(|id| !id.is_empty()) else {
            return;
        };
        let file_path = resolved.file_path.clone();
        self.store.remember(
            &tool_use_id,
            StoredPreview {
                file_path: resolved.file_path,
                old_content: resolved.old_content,
                new_content: resolved.new_content,
                hunks: resolved.hunks,
                input: review.tool_input,
                tool_name: review.tool_name,
                session_id: Some(review.session_id),
                control_request_id: Some(review.control_request_id),
            },
        );

        // Watch from the moment the review exists, so a change that lands while the user is still
        // reading is reported rather than discovered at approval (#359). Not awaited: the
        // permission prompt is what the user is waiting on.
        let watches = Arc::clone(&self.watches);
        tokio::spawn(async move { watches.watch(&tool_use_id, &file_path).await });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::test_support::Rig;
    use serde_json::json;
    use std::path::PathBuf;
    use std::time::Duration;

    // What happens when the CLI asks permission for a file edit: the change is stored, so some
    // surface can show it. Storing is the part that must never be skipped. Every review reads this
    // entry, so dropping it would leave the file name in the prompt with nothing to open.

    fn request(rig: &Rig, file_path: &str) -> PermissionReview {
        PermissionReview {
            session_id: "sess-1".into(),
            working_dir: Some(rig.dir_path()),
            tool_name: "Write".into(),
            tool_input: json!({ "file_path": file_path, "content": "after\n" })
                .as_object()
                .cloned()
                .unwrap(),
            tool_use_id: Some("toolu_1".into()),
            control_request_id: "ctrl-1".into(),
        }
    }

    #[tokio::test]
    async fn stores_the_change() {
        let rig = Rig::new();
        let path = rig.write("cart.js", "before\n");

        rig.reviews
            .prepare_permission_review(request(&rig, &path))
            .await;

        assert!(rig.reviews.peek_preview("toolu_1").is_some());
    }

    // The surfaces are opened by `OPEN_DIFF`, which the webview asks. Opening one from here as well
    // is what put two reviews of the same edit on screen.
    #[tokio::test]
    async fn opens_no_surface_itself() {
        let rig = Rig::new();
        let path = rig.write("cart.js", "before\n");

        rig.reviews
            .prepare_permission_review(request(&rig, &path))
            .await;
        tokio::time::sleep(Duration::from_millis(30)).await;

        assert!(rig.host.opened_windows().is_empty());
        assert!(rig.host.closed_windows().is_empty());
    }

    #[tokio::test]
    async fn keeps_the_stored_change_faithful_to_what_was_proposed() {
        let rig = Rig::new();
        let path = rig.write("cart.js", "before\n");

        rig.reviews
            .prepare_permission_review(request(&rig, &path))
            .await;

        let stored = rig.reviews.peek_preview("toolu_1").unwrap();
        assert_eq!(stored.file_path, path);
        assert_eq!(stored.old_content, "before\n");
        assert_eq!(stored.new_content, "after\n");
        // The request it answers travels with it, so a reopened review can answer it.
        assert_eq!(stored.session_id.as_deref(), Some("sess-1"));
        assert_eq!(stored.control_request_id.as_deref(), Some("ctrl-1"));
        assert_eq!(stored.tool_name, "Write");
        assert_eq!(stored.input["content"], "after\n");
        assert_eq!(stored.hunks.len(), 1);
    }

    // Proves the assertions above are reading a real run: a tool that edits no file must leave
    // nothing behind, so a test that always found an entry would be finding one this function did
    // not store.
    #[tokio::test]
    async fn stores_nothing_for_a_tool_that_edits_no_file() {
        let rig = Rig::new();
        let mut bash = request(&rig, "unused");
        bash.tool_name = "Bash".into();
        bash.tool_input = json!({ "command": "ls" }).as_object().cloned().unwrap();
        bash.tool_use_id = Some("toolu_bash".into());

        rig.reviews.prepare_permission_review(bash).await;

        assert!(rig.reviews.peek_preview("toolu_bash").is_none());
        assert!(rig.reviews.store().is_empty());
    }

    #[tokio::test]
    async fn stores_nothing_for_a_request_it_could_not_answer_by_id() {
        let rig = Rig::new();
        let path = rig.write("cart.js", "before\n");
        let mut anonymous = request(&rig, &path);
        anonymous.tool_use_id = None;
        rig.reviews.prepare_permission_review(anonymous).await;
        let mut empty = request(&rig, &path);
        empty.tool_use_id = Some(String::new());
        rig.reviews.prepare_permission_review(empty).await;

        assert!(rig.reviews.store().is_empty());
        assert!(rig.host.watched().is_empty());
    }

    #[tokio::test]
    async fn stores_nothing_for_an_edit_that_would_change_nothing() {
        let rig = Rig::new();
        let path = rig.write("cart.js", "after\n");

        rig.reviews
            .prepare_permission_review(request(&rig, &path))
            .await;

        assert!(rig.reviews.store().is_empty());
    }

    // Watched from the moment the review exists, so a change that lands while the user is still
    // reading is reported rather than discovered at approval (#359).
    #[tokio::test]
    async fn starts_watching_the_file_the_review_is_about() {
        let rig = Rig::new();
        let path = rig.write("cart.js", "before\n");

        rig.reviews
            .prepare_permission_review(request(&rig, &path))
            .await;
        rig.wait_for(|| rig.host.watched() == [PathBuf::from(&path)])
            .await;

        assert_eq!(rig.reviews.watches().len(), 1);
    }

    #[tokio::test]
    async fn stops_watching_when_the_request_is_answered() {
        let rig = Rig::new();
        let path = rig.write("cart.js", "before\n");
        rig.reviews
            .prepare_permission_review(request(&rig, &path))
            .await;
        rig.wait_for(|| rig.host.is_watching(&path)).await;

        rig.reviews.take_preview("toolu_1");

        assert!(!rig.host.is_watching(&path));
    }

    // The watch is started on a task of its own, so the answer can come first (a prompt answered
    // from the chat before the task got to run). Its `stop` then found nothing, and the watch that
    // started afterwards belonged to a review that was over.
    #[tokio::test]
    async fn a_review_answered_before_its_watch_started_is_not_watched_at_all() {
        let rig = Rig::new();
        let path = rig.write("cart.js", "before\n");
        rig.reviews
            .prepare_permission_review(request(&rig, &path))
            .await;
        // No await since the task was spawned: it has not run yet.
        assert!(rig.host.watched().is_empty());

        rig.reviews.take_preview("toolu_1");
        tokio::time::sleep(Duration::from_millis(100)).await;

        assert!(rig.host.watched().is_empty(), "a watch was started");
        assert_eq!(rig.host.live_watches(), 0);
        assert!(rig.reviews.watches().is_empty());
    }

    #[tokio::test]
    async fn closing_a_review_window_is_told_to_the_host_and_never_fails() {
        let rig = Rig::new();
        rig.reviews.close_review_window("toolu_1");
        rig.wait_for(|| rig.host.closed_windows() == ["toolu_1"])
            .await;

        rig.host.fail_closing();
        rig.reviews.close_review_window("toolu_2");
        rig.wait_for(|| rig.host.closed_windows().len() == 2).await;
    }
}
