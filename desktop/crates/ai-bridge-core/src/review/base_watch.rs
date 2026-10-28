//! Tell an open review that the file under it has moved (#359).
//!
//! Ports `backend/src/core/features/reviewBaseWatch.ts` and the watch half of
//! `reviewBaseGate.test.ts`.
//!
//! Watching starts when a review is stored and stops when it is answered, so the window being
//! watched is exactly the window in which the base can go stale.
//!
//! HOW the change is noticed is the host's business, not this module's: it asks
//! [`crate::Host::watch_file`] rather than reaching for a file watcher itself. That is what keeps
//! every environment covered - the first cut of this feature wired the IDE path straight through
//! and left the standalone backend with nothing (CLAUDE.md, "The Bridge Is the Only Two-Way Path").
//! The desktop host watches the folder with `notify` ([`crate::files::watch`]).
//!
//! This is the early-warning half. It can miss, so it is deliberately NOT what keeps the file safe:
//! the approval gate re-reads the file at the moment of writing. Detection is a convenience; the
//! gate is the guarantee.

use super::preview::PreviewStore;
use super::review_base::{base_changed_payload, compare_review_base, BaseComparison};
use crate::host::{FileChanged, Host, ReviewBaseChange, ReviewBaseNotice, WatchHandle};
use crate::protocol::{Envelope, MessageType};
use crate::router::Sink;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

/// What one review's watch keeps between file events.
#[derive(Default)]
struct WatchState {
    /// Dropping the handle stops the watch.
    handle: Option<WatchHandle>,
    /// A check is running.
    checking: bool,
    /// A change arrived while a check was running, so the file is read once more afterwards.
    pending: bool,
}

/// One watch per still-open review. Compared by identity (`Arc::ptr_eq`): a watch replaced by a
/// retried edit on the same request must not be mistaken for its successor.
struct ReviewWatch {
    state: Mutex<WatchState>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

/// The watches of the reviews that are still open, and what they need to report a change.
pub struct BaseWatches {
    watching: Mutex<HashMap<String, Arc<ReviewWatch>>>,
    store: Arc<PreviewStore>,
    sink: Arc<dyn Sink>,
    host: Arc<dyn Host>,
}

impl BaseWatches {
    pub fn new(store: Arc<PreviewStore>, sink: Arc<dyn Sink>, host: Arc<dyn Host>) -> Arc<Self> {
        Arc::new(Self {
            watching: Mutex::new(HashMap::new()),
            store,
            sink,
            host,
        })
    }

    /// Whether `entry` is still the watch of `tool_use_id`.
    fn is_current(&self, tool_use_id: &str, entry: &Arc<ReviewWatch>) -> bool {
        lock(&self.watching)
            .get(tool_use_id)
            .is_some_and(|current| Arc::ptr_eq(current, entry))
    }

    /// How many reviews are being watched.
    pub fn len(&self) -> usize {
        lock(&self.watching).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Start watching the file `tool_use_id`'s review is about.
    ///
    /// Never fails and never blocks the caller for long: the permission prompt is what the user is
    /// waiting on, and a watch we could not start must not hold it up. Returns quietly when there is
    /// nothing to watch, a review that is no longer stored included.
    pub async fn watch(self: &Arc<Self>, tool_use_id: &str, file_path: &str) {
        // Replace any watch left from a retried edit on the same request, so a superseded one
        // cannot outlive it.
        self.stop(tool_use_id);
        let entry = Arc::new(ReviewWatch {
            state: Mutex::new(WatchState::default()),
        });
        lock(&self.watching).insert(tool_use_id.to_owned(), Arc::clone(&entry));

        // The review may already be answered: this runs on a task of its own, so the answer can
        // come first, and its `stop` found nothing to stop. Looked at AFTER registering, so an
        // answer that comes from here on finds the entry and stops it, and one that came before
        // is seen here. Either way the watch cannot outlive its review.
        if self.store.peek(tool_use_id).is_none() {
            let mut watching = lock(&self.watching);
            if watching
                .get(tool_use_id)
                .is_some_and(|current| Arc::ptr_eq(current, &entry))
            {
                watching.remove(tool_use_id);
            }
            return;
        }

        let runtime = tokio::runtime::Handle::current();
        let on_changed: FileChanged = {
            let (watches, entry, tool_use_id) =
                (Arc::clone(self), Arc::clone(&entry), tool_use_id.to_owned());
            Arc::new(move || watches.file_changed(&runtime, &tool_use_id, &entry))
        };

        match self
            .host
            .watch_file(PathBuf::from(file_path), on_changed)
            .await
        {
            Ok(handle) => {
                if self.is_current(tool_use_id, &entry) {
                    lock(&entry.state).handle = Some(handle);
                }
                // else: the review was answered (or replaced) while the watch was starting, and
                // dropping the handle stops it.
            }
            Err(error) => {
                {
                    let mut watching = lock(&self.watching);
                    if watching
                        .get(tool_use_id)
                        .is_some_and(|current| Arc::ptr_eq(current, &entry))
                    {
                        watching.remove(tool_use_id);
                    }
                }
                tracing::warn!(tool_use_id, %error, "could not watch the review base");
            }
        }
    }

    /// Stop watching, once the review is answered or replaced.
    pub fn stop(&self, tool_use_id: &str) {
        // Removed under the lock, dropped (and so stopped) outside it.
        let entry = lock(&self.watching).remove(tool_use_id);
        if let Some(entry) = entry {
            let handle = lock(&entry.state).handle.take();
            drop(handle);
        }
    }

    /// Stop every watch (test seam; production stops watches as reviews are answered).
    pub fn stop_all(&self) {
        let ids: Vec<String> = lock(&self.watching).keys().cloned().collect();
        for id in ids {
            self.stop(&id);
        }
    }

    /// A change reached the watch (from the host's thread). Starts a check, or asks the check that
    /// is running to read once more: one delivery and one reread however many saves arrive.
    fn file_changed(
        self: &Arc<Self>,
        runtime: &tokio::runtime::Handle,
        tool_use_id: &str,
        entry: &Arc<ReviewWatch>,
    ) {
        if !self.is_current(tool_use_id, entry) {
            return;
        }
        {
            let mut state = lock(&entry.state);
            state.pending = true;
            if state.checking {
                return;
            }
            state.checking = true;
        }
        let (watches, entry, tool_use_id) =
            (Arc::clone(self), Arc::clone(entry), tool_use_id.to_owned());
        runtime.spawn(async move {
            // Cleared on the way out even if a check panics, or no later save would ever be
            // checked again. (The normal exit clears it itself, under the same lock as its last
            // look at `pending`.)
            let mut guard = CheckingGuard {
                entry: Arc::clone(&entry),
                armed: true,
            };
            loop {
                lock(&entry.state).pending = false;
                watches.report_if_base_moved(&tool_use_id, &entry).await;
                let mut state = lock(&entry.state);
                if state.pending && watches.is_current(&tool_use_id, &entry) {
                    continue;
                }
                state.checking = false;
                guard.armed = false;
                break;
            }
        });
    }

    /// Check the review against disk and tell the surface when it has moved.
    ///
    /// The preview is peeked, not taken: the question is still open, and the answer still needs the
    /// entry.
    async fn report_if_base_moved(&self, tool_use_id: &str, entry: &Arc<ReviewWatch>) {
        if !self.is_current(tool_use_id, entry) {
            return;
        }
        let Some(preview) = self.store.peek(tool_use_id) else {
            // Answered while the notification was in flight - nothing to warn about.
            self.stop(tool_use_id);
            return;
        };

        // No selection is passed: the reviewer has not answered yet, so every change is worth
        // reporting. Which regions they end up keeping is the gate's question, not this one's.
        let comparison = compare_review_base(&preview.file_path, &preview.old_content, None).await;
        if !self.is_current(tool_use_id, entry) {
            return;
        }
        let BaseComparison::Changed {
            overlaps_accepted, ..
        } = comparison
        else {
            return;
        };

        let notice = ReviewBaseNotice {
            tool_use_id: tool_use_id.to_owned(),
            file_path: preview.file_path.clone(),
            reason: ReviewBaseChange::Changed,
            overlaps_accepted,
            // Not the gate: nothing was blocked, the reviewer is simply being warned while they
            // still have time to act on it.
            blocked_approval: false,
        };
        // Sent to every window, for the same reason the gate is (see
        // `Reviews::hold_approval_if_base_moved`): the window drawing the review may never have
        // subscribed to the session. The payload carries its own address, so every other window
        // ignores it.
        if let Err(error) = self.sink.broadcast(Envelope::broadcast(
            MessageType::REVIEW_BASE_CHANGED,
            base_changed_payload(&notice),
        )) {
            tracing::warn!(%error, "could not broadcast that a review base changed");
        }
        // The host too. Keep only this check in flight until both recipients have accepted it; a
        // failed host notification must not take the watch down.
        if let Err(error) = self.host.notify_review_base_changed(notice).await {
            tracing::warn!(%error, "could not warn the host its review base moved");
        }
        tracing::info!(
            tool_use_id,
            file_path = %preview.file_path,
            "review base changed; told the review surface"
        );
    }
}

/// Clears `checking` when a check task ends without having done so itself.
struct CheckingGuard {
    entry: Arc<ReviewWatch>,
    armed: bool,
}

impl Drop for CheckingGuard {
    fn drop(&mut self) {
        if self.armed {
            lock(&self.entry.state).checking = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::preview::StoredPreview;
    use crate::review::test_support::Rig;
    use serde_json::Map;
    use std::time::Duration;

    fn stored(path: &str, base: &str) -> StoredPreview {
        StoredPreview {
            file_path: path.into(),
            old_content: base.into(),
            new_content: "ONE\n".into(),
            hunks: vec![],
            input: Map::new(),
            tool_name: "Write".into(),
            session_id: Some("sess-1".into()),
            control_request_id: Some("ctrl-1".into()),
        }
    }

    fn lines(n: usize) -> String {
        (1..=n)
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\n")
            + "\n"
    }

    /// The pushes of one type, with their payloads.
    fn pushes(rig: &Rig) -> Vec<serde_json::Value> {
        rig.broadcasts_of(MessageType::REVIEW_BASE_CHANGED)
    }

    async fn settle() {
        tokio::time::sleep(Duration::from_millis(60)).await;
    }

    // The watch is asked for through the host, never opened here. That indirection is the point: a
    // host that relays saves it already sees and one that watches the folder itself are both
    // covered. So these tests assert the host is ASKED rather than how it answers.

    #[tokio::test]
    async fn asks_the_host_to_watch_the_file_the_review_is_about() {
        let rig = Rig::new();
        let path = rig.write("w.txt", &lines(10));
        rig.reviews
            .store()
            .remember("t-watch", stored(&path, &lines(10)));

        rig.reviews.watches().watch("t-watch", &path).await;

        assert_eq!(rig.host.watched(), [PathBuf::from(&path)]);
        assert_eq!(rig.reviews.watches().len(), 1);
    }

    #[tokio::test]
    async fn tells_the_review_surface_when_the_watched_file_moved() {
        let rig = Rig::new();
        let base = lines(10);
        let path = rig.write("s.txt", &base);
        rig.reviews.store().remember("t-save", stored(&path, &base));
        rig.reviews.watches().watch("t-save", &path).await;

        // The environment notices a save, after the content really changed.
        rig.write("s.txt", &base.replace("line 2\n", "line 2 SAVED\n"));
        rig.host.fire(&path);
        settle().await;

        let pushed = pushes(&rig);
        assert_eq!(pushed.len(), 1);
        // Not the gate: nothing was blocked, the reviewer is being warned early.
        assert_eq!(
            pushed[0],
            serde_json::json!({
                "toolUseId": "t-save", "filePath": path, "reason": "changed",
                "overlapsAccepted": true, "blockedApproval": false
            })
        );
        // The host is told too.
        assert_eq!(rig.host.notices().len(), 1);
        assert!(!rig.host.notices()[0].blocked_approval);
    }

    #[tokio::test]
    async fn stays_quiet_when_the_save_did_not_change_the_content() {
        let rig = Rig::new();
        let base = lines(10);
        let path = rig.write("q.txt", &base);
        rig.reviews
            .store()
            .remember("t-quiet", stored(&path, &base));
        rig.reviews.watches().watch("t-quiet", &path).await;

        rig.host.fire(&path);
        settle().await;

        assert!(pushes(&rig).is_empty());
    }

    #[tokio::test]
    async fn keeps_one_delivery_and_one_reread_when_repeated_saves_meet_a_slow_recipient() {
        let rig = Rig::new();
        let path = rig.write("slow-recipient.txt", "changed\n");
        rig.reviews
            .store()
            .remember("t-slow", stored(&path, &lines(10)));
        // The host holds each notification until the test lets it go.
        let gate = rig.host.hold_notices();
        rig.reviews.watches().watch("t-slow", &path).await;

        rig.host.fire(&path);
        rig.wait_for(|| pushes(&rig).len() == 1).await;
        for _ in 0..100 {
            rig.host.fire(&path);
        }
        settle().await;
        // The first delivery has not finished, so nothing else was started.
        assert_eq!(pushes(&rig).len(), 1);

        gate.release_all();
        rig.wait_for(|| pushes(&rig).len() == 2).await;
        settle().await;
        // One reread covered all hundred saves.
        assert_eq!(pushes(&rig).len(), 2);
        assert_eq!(rig.host.notices().len(), 2);
    }

    #[tokio::test]
    async fn stops_watching_once_the_review_is_answered() {
        // Otherwise a long session accumulates one watcher per answered review.
        let rig = Rig::new();
        let path = rig.write("stop.txt", &lines(10));
        rig.reviews
            .store()
            .remember("t-stop", stored(&path, &lines(10)));
        rig.reviews.watches().watch("t-stop", &path).await;
        assert!(rig.host.is_watching(&path));

        rig.reviews.take_preview("t-stop");

        assert!(!rig.host.is_watching(&path));
        assert!(rig.reviews.watches().is_empty());
    }

    #[tokio::test]
    async fn survives_a_host_that_cannot_watch() {
        // Watching is best effort by contract - the gate is what protects the file - so a host
        // that refuses must not take the permission prompt down.
        let rig = Rig::new();
        rig.host.refuse_watching();
        let path = rig.write("nowatch.txt", &lines(10));
        rig.reviews
            .store()
            .remember("t-nowatch", stored(&path, &lines(10)));

        rig.reviews.watches().watch("t-nowatch", &path).await;

        assert!(rig.reviews.watches().is_empty());
    }

    #[tokio::test]
    async fn a_retried_edit_replaces_the_watch_it_superseded() {
        let rig = Rig::new();
        let base = lines(10);
        let path = rig.write("retry.txt", &base);
        rig.reviews
            .store()
            .remember("t-retry", stored(&path, &base));

        rig.reviews.watches().watch("t-retry", &path).await;
        rig.reviews.watches().watch("t-retry", &path).await;

        assert_eq!(rig.reviews.watches().len(), 1);
        assert_eq!(rig.host.live_watches(), 1);
    }

    #[tokio::test]
    async fn a_review_answered_while_the_notification_was_in_flight_is_left_alone() {
        let rig = Rig::new();
        let base = lines(10);
        let path = rig.write("gone.txt", &base);
        rig.reviews.store().remember("t-gone", stored(&path, &base));
        rig.reviews.watches().watch("t-gone", &path).await;

        // The entry vanishes without anyone consuming it (the cap swept it).
        rig.reviews.store().clear();
        rig.write("gone.txt", "other\n");
        rig.host.fire(&path);
        settle().await;

        assert!(pushes(&rig).is_empty());
        // And the watch released itself.
        assert!(rig.reviews.watches().is_empty());
    }

    #[tokio::test]
    async fn a_watch_asked_for_after_its_review_was_answered_never_starts() {
        let rig = Rig::new();
        let base = lines(10);
        let path = rig.write("over.txt", &base);
        rig.reviews.store().remember("t-over", stored(&path, &base));
        // Answered before the watch was asked for: the answer's `stop` found nothing to stop.
        rig.reviews.take_preview("t-over");

        rig.reviews.watches().watch("t-over", &path).await;

        assert!(rig.reviews.watches().is_empty());
        assert_eq!(rig.host.watch_requests(), 0, "the host was asked to watch");
        assert_eq!(rig.host.live_watches(), 0);
    }

    #[tokio::test]
    async fn a_watch_that_finishes_starting_after_its_review_was_answered_is_stopped() {
        let rig = Rig::new();
        let base = lines(10);
        let path = rig.write("late.txt", &base);
        rig.reviews.store().remember("t-late", stored(&path, &base));
        let starting = rig.host.hold_watch_start();

        let watches = Arc::clone(rig.reviews.watches());
        let task = tokio::spawn({
            let path = path.clone();
            async move { watches.watch("t-late", &path).await }
        });
        rig.wait_for(|| rig.host.watch_requests() == 1).await;

        // Answered before the host had the watch running.
        rig.reviews.take_preview("t-late");
        starting.release_all();
        task.await.unwrap();

        assert_eq!(rig.host.live_watches(), 0);
    }
}
