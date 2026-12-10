//! The windows that are open now, and when they are written down.
//!
//! The app crate reads the facts of a window (its page, its place, whether it is maximized) and hands
//! them to a [`WindowTracker`]; the tracker keeps the list the file will hold and decides everything
//! else. When a window moves, resizes or changes focus the app only says so ([`WindowTracker::touch`]):
//! the facts are read when the timer fires ([`WindowTracker::set_refresh`]), because the moment of the
//! event is the wrong one to read them (a window being maximized reports its new place a moment
//! before it reports that it is maximized, and that place is not its normal one). The facts are handed
//! over directly ([`WindowTracker::observe_all`]) where the moment is right: when a window is about to
//! close, and when the updater is about to end the process.
//!
//! * **The merge.** One entry per window label, in the order the windows were first seen (the first
//!   takes the `main` label on the next start). A page that does not come back (`diff/...`, the
//!   project selector) takes its window out of the list. While a window is maximized or minimized
//!   the entry keeps the last *normal* geometry, because that is what un-maximizing the restored
//!   window should give (a maximized window reports the size of the screen, a minimized one reports
//!   a place far off every monitor).
//! * **The closing rule** ([`WindowTracker::closing`]). Closing a window while others stay open takes
//!   it out of the list, **after [`CLOSE_GRACE`]**; closing the last one keeps it. The list is not
//!   touched when the app quits or the updater installs, so the windows open at that moment are what
//!   comes back. This is the browser rule: the last window you closed comes back.
//!
//!   The grace period is for the end of the Windows session. A log-off or a shutdown may close the
//!   windows of the app one by one, and each of those closes looks like the user closing a window; if
//!   each took its window out of the list, only the last would come back. So a close that leaves
//!   others open waits: if another close, the exit of the app or the updater's save comes within the
//!   period, the removals that waited are cancelled and every window stays (and so does each close
//!   that follows, as long as they keep coming within the period of the one before). If the process
//!   is gone before the period ends, the file still holds the window, which is the same outcome.
//!   The file is written at once at each close all the same (with the window still in it), so that
//!   what the windows looked like is on disk.
//! * **The debounce.** Moving or resizing a window reports many times a second, so a change is
//!   written [`SAVE_DELAY`] after the last one. [`WindowTracker::closing`] and
//!   [`WindowTracker::save_now`] write at once; [`WindowTracker::flush`] writes what is still
//!   waiting (the exit path). The end of a grace period writes a snapshot of its own, which makes the
//!   timer of a change obsolete (one that waits ends without reading the windows, one that is
//!   reading has its facts dropped); so it always arms a new one after its write, and the change is
//!   not lost.
//! * **Writes that overtake each other.** A write is a *snapshot* of the list taken under the same
//!   lock as the decision it follows (a timer's generation check, a close, a save), with the
//!   generation it was taken at. The file refuses a snapshot older than the newest one it holds
//!   ([`super::file::save_if`], asked inside the file's turn), so a timer that took its snapshot,
//!   was slow, and wrote after a close, cannot put the closed window back. The decision that removes a
//!   window and the bump of the generation that makes every older timer drop its facts are one lock,
//!   so a timer cannot merge its facts in between.
//!
//! The tracker has no windowing system in it: the facts come from a function the app gives it, so it
//! works in tests with no window.

use super::file::save_if;
use super::{restorable_route, Geometry, SavedWindow};
use crate::settings::atomic_json::JsonUpdate;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::runtime::Handle;

/// How long after the last change the file is written.
pub const SAVE_DELAY: Duration = Duration::from_millis(500);

/// How long a close that leaves other windows open waits before it takes its window out of the
/// list (see the module docs: the end of the Windows session closes windows one by one).
pub const CLOSE_GRACE: Duration = Duration::from_secs(2);

/// What the app crate read from one window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowFacts {
    /// The page as the window has it now: path and query, with or without the leading slash.
    pub route: String,
    /// The outer position and inner size in physical pixels; `None` while the window is minimized
    /// (it then reports a place that is on no monitor).
    pub geometry: Option<Geometry>,
    pub maximized: bool,
    pub minimized: bool,
}

/// Reads the facts of every window that is open now, with their labels. Called on a thread of its own
/// (the answers are round trips to the window thread).
pub type Refresh = Arc<dyn Fn() -> Vec<(String, WindowFacts)> + Send + Sync>;

/// The list as it was at one moment, taken under the lock of the decision that wants it written.
struct Snapshot {
    /// The generation it was taken at: a later snapshot has a higher one.
    generation: u64,
    windows: Vec<SavedWindow>,
    /// The mark of the save before an update's install, which every later write keeps.
    update_restart: Option<u64>,
}

#[derive(Default)]
struct State {
    /// One entry per window label, first seen first.
    windows: Vec<(String, SavedWindow)>,
    /// Counts the changes that asked for a write. A timer writes only when no change has come after
    /// the one that started it; the timers of the others end without writing.
    generation: u64,
    /// A change is waiting for its timer.
    waiting: bool,
    /// The generation of the newest snapshot the file was given. An older one is not written.
    written: u64,
    /// Windows the user closed within the last [`CLOSE_GRACE`], while others stayed open: they leave
    /// the list when the period ends, unless something cancels it first.
    closing: Vec<String>,
    /// A second close came within the period of the first: the windows are being closed one after
    /// the other (a log-off), and none of them leaves the list. Lasts until a period passes without
    /// a close.
    burst: bool,
    /// Counts the changes of `closing` and `burst`: a grace timer acts only if it is the newest.
    grace_generation: u64,
    /// When the list was saved for an update's install ([`WindowTracker::save_for_update`]). Every
    /// write from then on carries the mark, so a window event between the save and the installer's
    /// end of the process cannot take it out of the file again.
    update_restart: Option<u64>,
}

impl State {
    fn snapshot(&self) -> Snapshot {
        Snapshot {
            generation: self.generation,
            windows: self
                .windows
                .iter()
                .map(|(_, window)| window.clone())
                .collect(),
            update_restart: self.update_restart,
        }
    }

    /// A change that wants the list written now, which makes every timer that waits obsolete: the
    /// generation moves on, and the snapshot is taken at the new one.
    fn snapshot_now(&mut self) -> Snapshot {
        self.generation += 1;
        self.waiting = false;
        self.snapshot()
    }

    /// Cancel the removals that wait, and the burst. True when there was anything to cancel.
    fn keep_everything(&mut self) -> bool {
        let had = !self.closing.is_empty() || self.burst;
        self.closing.clear();
        self.burst = false;
        self.grace_generation += 1;
        had
    }
}

/// Lets a test stop a write between its snapshot and its turn at the file.
#[cfg(test)]
type Pause = Arc<
    dyn Fn(u64) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> + Send + Sync,
>;

#[cfg(test)]
type Hook = Arc<dyn Fn() + Send + Sync>;

struct Inner {
    file: PathBuf,
    runtime: Handle,
    delay: Duration,
    grace: Duration,
    state: Mutex<State>,
    refresh: Mutex<Option<Refresh>>,
    /// Called with the snapshot's generation, before the write asks the file for its turn.
    #[cfg(test)]
    pause_before_file: Mutex<Option<Pause>>,
    /// Called while the state is locked, after a grace period removed its windows and before it moved
    /// the generation on.
    #[cfg(test)]
    in_expiry: Mutex<Option<Hook>>,
}

impl Inner {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// What a timer does when it fires, if it is still the newest: read the windows, fold what they
    /// say into the list, write it. Anything that changed the list meanwhile (a newer change, a
    /// close, a save) has taken the timer's place, and the facts read here are dropped.
    async fn refresh_and_write(&self, generation: u64) {
        let refresh = self
            .refresh
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        let facts = match refresh {
            Some(refresh) => match tokio::task::spawn_blocking(move || refresh()).await {
                Ok(facts) => facts,
                Err(_) => return,
            },
            None => Vec::new(),
        };
        let Some(snapshot) = self.fold_facts(generation, facts) else {
            return;
        };
        self.write(snapshot).await;
    }

    /// The generation check, the merge of the facts and the snapshot, under one lock: the list that
    /// is written is the list the check approved. `None` when something has changed it since the
    /// timer started (its facts are older than that).
    fn fold_facts(&self, generation: u64, facts: Vec<(String, WindowFacts)>) -> Option<Snapshot> {
        let mut state = self.state();
        if state.generation != generation {
            return None;
        }
        for (label, facts) in facts {
            merge(&mut state, &label, facts);
        }
        Some(state.snapshot())
    }

    /// Write a snapshot. A failure is logged and costs the write. The file gives it its turn, and
    /// then asks whether a newer snapshot has been written meanwhile: if so this one is dropped.
    async fn write(&self, snapshot: Snapshot) {
        #[cfg(test)]
        {
            let pause = self
                .pause_before_file
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            if let Some(pause) = pause {
                pause(snapshot.generation).await;
            }
        }
        let generation = snapshot.generation;
        let result = save_if(
            &self.file,
            &snapshot.windows,
            snapshot.update_restart,
            || {
                let mut state = self.state();
                if generation < state.written {
                    tracing::debug!(
                        generation,
                        newer = state.written,
                        "a newer list was written first, so this one is dropped"
                    );
                    return false;
                }
                state.written = generation;
                true
            },
        )
        .await;
        if let JsonUpdate::Error(error) = result {
            tracing::warn!(%error, "the windows could not be saved");
        }
    }

    /// The end of a grace period (see the module docs): the windows closed within it leave the list,
    /// if it is still the newest period, it was not a burst, and a window stays. The removal and the
    /// move of the generation are one lock; the file is written after it.
    ///
    /// A change that was reported meanwhile (a move, a resize, a page) has a debounce timer, and the
    /// timer is in one of two places: it waits, or it has fired and is reading the windows. The move
    /// of the generation makes the first end without reading the windows, and makes [`fold_facts`]
    /// drop the facts the second read, and this write has not read the windows either. So the change
    /// would stay out of the file until the next window event - for ever, if the process ends first
    /// (a crash, a kill, a log-off). A removal that wrote therefore always arms a new timer after
    /// the write, whether or not a timer waited: the one that is reading cannot be told from one
    /// that is not (it has cleared `waiting`), and an extra read and write is all it costs. The
    /// timer reads only the windows that are open, so the one that was just closed is not brought
    /// back.
    async fn grace_elapsed(self: &Arc<Self>, grace_generation: u64) {
        let snapshot = {
            let mut state = self.state();
            if state.grace_generation != grace_generation {
                return;
            }
            let burst = std::mem::take(&mut state.burst);
            let closed = std::mem::take(&mut state.closing);
            if burst || closed.is_empty() {
                return;
            }
            // The closing rule again, now that the period is over: the last window stays, whatever
            // happened to the others meanwhile.
            let stays = state
                .windows
                .iter()
                .filter(|(label, _)| !closed.contains(label))
                .count();
            if stays == 0 {
                return;
            }
            state.windows.retain(|(label, _)| !closed.contains(label));
            #[cfg(test)]
            {
                let hook = self
                    .in_expiry
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone();
                if let Some(hook) = hook {
                    hook();
                }
            }
            state.snapshot_now()
        };
        self.write(snapshot).await;
        self.schedule();
    }

    /// (Re)start the timer: the write comes [`SAVE_DELAY`] after the last change. The timers of the
    /// earlier changes see that a newer one exists and end without writing. A timer is never cut
    /// off: it either ends before it writes or it finishes the write (an abort in the middle of the
    /// file would leave its temporary file behind).
    fn schedule(self: &Arc<Self>) {
        let generation = {
            let mut state = self.state();
            state.generation += 1;
            state.waiting = true;
            state.generation
        };
        let inner = Arc::clone(self);
        self.runtime.spawn(async move {
            tokio::time::sleep(inner.delay).await;
            {
                let mut state = inner.state();
                if state.generation != generation {
                    return;
                }
                state.waiting = false;
            }
            inner.refresh_and_write(generation).await;
        });
    }
}

#[derive(Clone)]
pub struct WindowTracker {
    inner: Arc<Inner>,
}

impl WindowTracker {
    /// A tracker that writes to `file`. `runtime` runs the timer of the debounce, so a change can
    /// be reported from any thread (the window events come from the main one).
    pub fn new(file: PathBuf, runtime: Handle) -> Self {
        Self::with_timing(file, runtime, SAVE_DELAY, CLOSE_GRACE)
    }

    pub fn with_delay(file: PathBuf, runtime: Handle, delay: Duration) -> Self {
        Self::with_timing(file, runtime, delay, CLOSE_GRACE)
    }

    /// [`WindowTracker::new`] with the debounce and the grace period replaced (tests shorten them).
    pub fn with_timing(file: PathBuf, runtime: Handle, delay: Duration, grace: Duration) -> Self {
        Self {
            inner: Arc::new(Inner {
                file,
                runtime,
                delay,
                grace,
                state: Mutex::new(State::default()),
                refresh: Mutex::new(None),
                #[cfg(test)]
                pause_before_file: Mutex::new(None),
                #[cfg(test)]
                in_expiry: Mutex::new(None),
            }),
        }
    }

    /// How the timer reads the windows when it fires (see the module docs). Without it the timer
    /// writes what the list holds.
    pub fn set_refresh(&self, refresh: Refresh) {
        *self.inner.refresh.lock().unwrap_or_else(|p| p.into_inner()) = Some(refresh);
    }

    /// Something happened to a window (it moved, resized, gained or lost focus): the list is read
    /// from the windows and written [`SAVE_DELAY`] after the last such report.
    pub fn touch(&self) {
        self.schedule();
    }

    /// The list as the file will hold it, with each window's label.
    pub fn windows(&self) -> Vec<(String, SavedWindow)> {
        self.inner.state().windows.clone()
    }

    /// A window the app is about to open from the file (or has just opened): it is in the list
    /// from now on, as it was saved, before any event has been read from it.
    pub fn seed(&self, label: &str, window: SavedWindow) {
        let changed = {
            let mut state = self.inner.state();
            set(&mut state, label, window)
        };
        if changed {
            self.schedule();
        }
    }

    /// The facts of one window. A page that does not come back takes the window out of the list.
    pub fn observe(&self, label: &str, facts: WindowFacts) {
        if self.merge(label, facts) {
            self.schedule();
        }
    }

    /// The facts of several windows at once: one write is scheduled for all of them.
    pub fn observe_all(&self, facts: impl IntoIterator<Item = (String, WindowFacts)>) {
        let mut changed = false;
        for (label, facts) in facts {
            changed |= self.merge(&label, facts);
        }
        if changed {
            self.schedule();
        }
    }

    /// A window that did not open, or is gone without having been closed by the user.
    pub fn forget(&self, label: &str) {
        let removed = {
            let mut state = self.inner.state();
            state.closing.retain(|l| l != label);
            let before = state.windows.len();
            state.windows.retain(|(l, _)| l != label);
            state.windows.len() != before
        };
        if removed {
            self.schedule();
        }
    }

    /// The user is closing the window `label`: the closing rule (see the module docs). The list is
    /// written at once, with the window still in it; the window leaves it [`CLOSE_GRACE`] later if
    /// others stay open and nothing else closes or exits meanwhile. The last window stays.
    pub async fn closing(&self, label: &str) {
        let (snapshot, grace) = {
            let mut state = self.inner.state();
            if !state.windows.iter().any(|(l, _)| l == label) {
                // A window that never came back anyway (a review): nothing to decide.
                return;
            }
            if state.closing.iter().any(|l| l == label) {
                // Asked twice for the same window.
                return;
            }
            let grace = if state.burst || !state.closing.is_empty() {
                // Another close within the period: the windows are closing one after the other.
                // Everything stays, and the period starts again.
                state.closing.clear();
                state.burst = true;
                state.grace_generation += 1;
                Some(state.grace_generation)
            } else if state.windows.len() > 1 {
                state.closing.push(label.to_owned());
                state.grace_generation += 1;
                Some(state.grace_generation)
            } else {
                // The last window stays, so that it comes back.
                None
            };
            (state.snapshot_now(), grace)
        };
        if let Some(grace) = grace {
            self.start_grace(grace);
        }
        self.inner.write(snapshot).await;
    }

    /// Write the list now, instead of when the timer fires. The process may end right after (the
    /// updater's install), so everything that is open stays: a close that waits is cancelled.
    pub async fn save_now(&self) {
        let snapshot = {
            let mut state = self.inner.state();
            state.keep_everything();
            state.snapshot_now()
        };
        self.inner.write(snapshot).await;
    }

    /// [`WindowTracker::save_now`] for an update's install, which ends the process and starts the new
    /// version: the file is marked (`updateRestart`), so that the start the installer makes brings the
    /// windows back as they were, the minimized ones minimized ([`super::Loaded::after_update`]).
    pub async fn save_for_update(&self) {
        let snapshot = {
            let mut state = self.inner.state();
            state.keep_everything();
            state.update_restart = Some(super::file::now_millis());
            state.snapshot_now()
        };
        self.inner.write(snapshot).await;
    }

    /// Write the list if a change is still waiting for its timer: the last thing the exit path does.
    /// The app is leaving, so a close that waits is cancelled too: the window stays.
    pub async fn flush(&self) {
        let waiting = {
            let mut state = self.inner.state();
            state.keep_everything();
            state.waiting
        };
        if waiting {
            self.save_now().await;
        }
    }

    /// Fold the facts into the entry of `label`. True when the list changed.
    fn merge(&self, label: &str, facts: WindowFacts) -> bool {
        merge(&mut self.inner.state(), label, facts)
    }

    /// (Re)start the debounce timer (see [`Inner::schedule`]).
    fn schedule(&self) {
        self.inner.schedule();
    }

    /// Start the timer that ends a grace period. The timers of the earlier periods find a newer
    /// `grace_generation` and end without doing anything.
    fn start_grace(&self, grace_generation: u64) {
        let inner = Arc::clone(&self.inner);
        self.inner.runtime.spawn(async move {
            tokio::time::sleep(inner.grace).await;
            inner.grace_elapsed(grace_generation).await;
        });
    }
}

/// Fold the facts into the entry of `label`. True when the list changed.
fn merge(state: &mut State, label: &str, facts: WindowFacts) -> bool {
    let Some(route) = restorable_route(&facts.route) else {
        let before = state.windows.len();
        state.windows.retain(|(l, _)| l != label);
        return state.windows.len() != before;
    };
    let known = state
        .windows
        .iter()
        .find(|(l, _)| l == label)
        .and_then(|(_, window)| window.geometry);
    // Maximized or minimized: the normal place stays what it was, unless there never was one.
    let geometry = if facts.maximized {
        known.or(facts.geometry)
    } else {
        facts.geometry.or(known)
    };
    set(
        state,
        label,
        SavedWindow {
            route,
            geometry,
            maximized: facts.maximized,
            minimized: facts.minimized,
        },
    )
}

/// Put `window` at the entry of `label` (appended when it is new). True when that changed anything.
fn set(state: &mut State, label: &str, window: SavedWindow) -> bool {
    match state.windows.iter_mut().find(|(l, _)| l == label) {
        Some((_, existing)) if *existing == window => false,
        Some((_, existing)) => {
            *existing = window;
            true
        }
        None => {
            state.windows.push((label.to_owned(), window));
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop_state::{load, FILE_NAME};
    use serde_json::Value;

    const DELAY: Duration = Duration::from_millis(150);

    fn geometry(x: i32, width: u32) -> Geometry {
        Geometry {
            x,
            y: 80,
            width,
            height: 820,
        }
    }

    fn facts(route: &str, x: i32) -> WindowFacts {
        WindowFacts {
            route: route.into(),
            geometry: Some(geometry(x, 1280)),
            maximized: false,
            minimized: false,
        }
    }

    /// `facts`, under a name the tests that have a variable called `facts` can still reach.
    fn facts_of(route: &str, x: i32) -> WindowFacts {
        facts(route, x)
    }

    fn tracker(dir: &tempfile::TempDir) -> WindowTracker {
        WindowTracker::with_delay(dir.path().join(FILE_NAME), Handle::current(), DELAY)
    }

    /// A grace period short enough to wait for.
    const GRACE: Duration = Duration::from_millis(250);

    fn tracker_with_grace(dir: &tempfile::TempDir, grace: Duration) -> WindowTracker {
        WindowTracker::with_timing(dir.path().join(FILE_NAME), Handle::current(), DELAY, grace)
    }

    /// A tracker whose debounce never fires within a test: the test is the only one that writes,
    /// and drives the timer's work itself.
    fn tracker_without_timers(dir: &tempfile::TempDir) -> WindowTracker {
        WindowTracker::with_timing(
            dir.path().join(FILE_NAME),
            Handle::current(),
            Duration::from_secs(3600),
            Duration::from_secs(3600),
        )
    }

    /// The end of the grace period, now: what its timer does when it fires.
    async fn end_grace(tracker: &WindowTracker) {
        let generation = tracker.inner.state().grace_generation;
        tracker.inner.grace_elapsed(generation).await;
    }

    /// Wait until `done` is true (at most five seconds).
    async fn until(mut done: impl FnMut() -> bool) {
        for _ in 0..500 {
            if done() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("it did not happen");
    }

    fn routes(tracker: &WindowTracker) -> Vec<String> {
        tracker
            .windows()
            .into_iter()
            .map(|(_, window)| window.route)
            .collect()
    }

    async fn on_disk(dir: &tempfile::TempDir) -> Vec<String> {
        load(&dir.path().join(FILE_NAME))
            .await
            .windows
            .into_iter()
            .map(|window| window.route)
            .collect()
    }

    /// Three windows, as a user has them: main on a chat, a second chat, the settings.
    fn three(tracker: &WindowTracker) {
        tracker.observe("main", facts("sessions/a?workingDir=%2Fp", 10));
        tracker.observe("w-2", facts("sessions/new?workingDir=%2Fp", 20));
        tracker.observe("settings", facts("settings/model?workingDir=%2Fp", 30));
    }

    #[tokio::test]
    async fn windows_are_listed_once_each_in_the_order_they_were_first_seen() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker(&dir);
        three(&tracker);
        // The same window again, moved and on another page: the same entry, updated.
        tracker.observe("main", facts("sessions/b?workingDir=%2Fp", 99));
        assert_eq!(
            routes(&tracker),
            [
                "sessions/b?workingDir=%2Fp",
                "sessions/new?workingDir=%2Fp",
                "settings/model?workingDir=%2Fp"
            ]
        );
        let labels: Vec<_> = tracker.windows().into_iter().map(|(l, _)| l).collect();
        assert_eq!(labels, ["main", "w-2", "settings"]);
        assert_eq!(tracker.windows()[0].1.geometry.unwrap().x, 99);
    }

    #[tokio::test]
    async fn a_review_window_is_never_listed_and_a_page_that_does_not_come_back_leaves_the_list() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker(&dir);
        tracker.observe("main", facts("sessions/a?workingDir=%2Fp", 10));
        tracker.observe("diff-toolu_1", facts("diff/toolu_1?workingDir=%2Fp", 20));
        assert_eq!(routes(&tracker), ["sessions/a?workingDir=%2Fp"]);
        // The chat window goes to the project selector.
        tracker.observe("main", facts("/", 10));
        assert!(routes(&tracker).is_empty());
        tracker.observe("main", facts("sessions/new?evil=1", 10));
        assert!(routes(&tracker).is_empty());
    }

    const A: &str = "sessions/a?workingDir=%2Fp";
    const NEW: &str = "sessions/new?workingDir=%2Fp";
    const SETTINGS: &str = "settings/model?workingDir=%2Fp";

    // The browser rule, with a grace period: the list is written at once with the window still in it,
    // and the window leaves it when the period is over.
    #[tokio::test]
    async fn closing_one_of_three_writes_at_once_and_removes_it_when_the_grace_period_ends() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker(&dir);
        three(&tracker);
        tracker.closing("w-2").await;
        // Written at once, nothing removed yet.
        assert_eq!(routes(&tracker), [A, NEW, SETTINGS]);
        assert_eq!(on_disk(&dir).await, [A, NEW, SETTINGS]);

        end_grace(&tracker).await;
        assert_eq!(routes(&tracker), [A, SETTINGS]);
        assert_eq!(on_disk(&dir).await, [A, SETTINGS]);
    }

    // The real timer: close one of three, then wait, and it is removed.
    #[tokio::test]
    async fn a_window_closed_while_others_stay_is_removed_by_the_timer_after_the_grace_period() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker_with_grace(&dir, GRACE);
        three(&tracker);
        tracker.closing("w-2").await;
        assert_eq!(routes(&tracker).len(), 3, "not removed at the close");

        until(|| routes(&tracker).len() == 2).await;
        assert_eq!(routes(&tracker), [A, SETTINGS]);
        let file = dir.path().join(FILE_NAME);
        until(|| {
            std::fs::read_to_string(&file)
                .map(|text| !text.contains("sessions/new"))
                .unwrap_or(false)
        })
        .await;
        assert_eq!(on_disk(&dir).await, [A, SETTINGS]);
    }

    #[tokio::test]
    async fn closing_the_last_window_keeps_it_so_that_it_comes_back() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker(&dir);
        three(&tracker);
        tracker.closing("main").await;
        end_grace(&tracker).await;
        tracker.closing("settings").await;
        end_grace(&tracker).await;
        assert_eq!(routes(&tracker), [NEW]);
        tracker.closing("w-2").await;
        end_grace(&tracker).await;
        assert_eq!(routes(&tracker), [NEW], "the last one stays");
        assert_eq!(on_disk(&dir).await, [NEW]);
    }

    // The end of a Windows session may close the windows one by one. Three closes within a second
    // look like that, and all three windows come back.
    #[tokio::test]
    async fn three_closes_within_the_grace_period_keep_all_three_windows() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker_with_grace(&dir, Duration::from_secs(2));
        three(&tracker);
        tracker.closing("main").await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        tracker.closing("w-2").await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        tracker.closing("settings").await;
        assert_eq!(routes(&tracker), [A, NEW, SETTINGS]);

        // The period ends (what the timers do when they fire): nothing leaves.
        end_grace(&tracker).await;
        assert_eq!(routes(&tracker), [A, NEW, SETTINGS]);
        assert_eq!(on_disk(&dir).await, [A, NEW, SETTINGS]);
    }

    #[tokio::test]
    async fn the_timers_of_a_burst_of_closes_remove_nothing_either() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker_with_grace(&dir, GRACE);
        three(&tracker);
        for label in ["main", "w-2", "settings"] {
            tracker.closing(label).await;
        }
        // Several periods pass, with every timer free to fire.
        tokio::time::sleep(GRACE * 4).await;
        assert_eq!(routes(&tracker), [A, NEW, SETTINGS]);
        assert_eq!(on_disk(&dir).await, [A, NEW, SETTINGS]);
    }

    // With three windows the closing rule alone keeps one when all three are closed. With a fourth the
    // burst is what keeps the others: without it three of the four would leave the list.
    #[tokio::test]
    async fn three_closes_of_four_windows_within_the_grace_period_keep_all_four() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker(&dir);
        three(&tracker);
        tracker.observe("w-4", facts("sessions/d?workingDir=%2Fp", 40));
        for label in ["main", "w-2", "settings"] {
            tracker.closing(label).await;
        }
        end_grace(&tracker).await;
        assert_eq!(routes(&tracker).len(), 4);
        assert_eq!(on_disk(&dir).await.len(), 4);
    }

    #[tokio::test]
    async fn two_closes_within_the_period_cancel_the_removal_of_the_first() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker(&dir);
        three(&tracker);
        tracker.closing("main").await;
        tracker.closing("w-2").await;
        end_grace(&tracker).await;
        assert_eq!(routes(&tracker), [A, NEW, SETTINGS], "neither was removed");
    }

    #[tokio::test]
    async fn a_close_after_a_burst_has_died_down_is_an_ordinary_close_again() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker(&dir);
        three(&tracker);
        tracker.closing("main").await;
        tracker.closing("w-2").await;
        end_grace(&tracker).await;
        assert_eq!(routes(&tracker).len(), 3);

        // A period without a close has passed: the next close waits alone and then leaves.
        tracker.closing("settings").await;
        end_grace(&tracker).await;
        assert_eq!(routes(&tracker), [A, NEW]);
        assert_eq!(on_disk(&dir).await, [A, NEW]);
    }

    #[tokio::test]
    async fn the_exit_of_the_app_within_the_grace_period_keeps_the_window() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker_with_grace(&dir, GRACE);
        three(&tracker);
        tracker.closing("w-2").await;
        // The exit path.
        tracker.flush().await;
        // The timer of the period fires, and finds that it was cancelled.
        tokio::time::sleep(GRACE * 4).await;
        assert_eq!(routes(&tracker), [A, NEW, SETTINGS]);
        assert_eq!(on_disk(&dir).await, [A, NEW, SETTINGS]);
    }

    #[tokio::test]
    async fn the_updaters_save_within_the_grace_period_keeps_the_window() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker_with_grace(&dir, GRACE);
        three(&tracker);
        tracker.closing("w-2").await;
        tracker.save_now().await;
        tokio::time::sleep(GRACE * 4).await;
        assert_eq!(routes(&tracker), [A, NEW, SETTINGS]);
        assert_eq!(on_disk(&dir).await, [A, NEW, SETTINGS]);
    }

    // The process dying inside the period leaves the window in the file, which is the same outcome.
    #[tokio::test]
    async fn the_file_still_holds_a_window_that_was_closed_a_moment_ago() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker_with_grace(&dir, Duration::from_secs(60));
        three(&tracker);
        tracker.closing("settings").await;
        assert_eq!(on_disk(&dir).await, [A, NEW, SETTINGS]);
    }

    #[tokio::test]
    async fn the_last_window_stays_even_when_the_others_failed_during_the_grace_period() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker(&dir);
        tracker.observe("main", facts("sessions/a?workingDir=%2Fp", 10));
        tracker.observe("w-2", facts("sessions/new?workingDir=%2Fp", 20));
        tracker.closing("main").await;
        // The other window was lost (it failed to open, say) before the period ended.
        tracker.forget("w-2");
        end_grace(&tracker).await;
        assert_eq!(
            routes(&tracker),
            [A],
            "the closing rule holds at the end too"
        );
    }

    #[tokio::test]
    async fn quitting_keeps_every_window_that_was_open() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker(&dir);
        three(&tracker);
        // The exit path: nothing is closed one by one, the waiting write is flushed.
        tracker.flush().await;
        assert_eq!(on_disk(&dir).await.len(), 3);
        // And a flush with nothing waiting writes nothing.
        std::fs::remove_file(dir.path().join(FILE_NAME)).unwrap();
        tracker.flush().await;
        assert!(!dir.path().join(FILE_NAME).exists());
    }

    #[tokio::test]
    async fn closing_a_window_that_was_never_listed_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker(&dir);
        tracker.observe("main", facts("sessions/a?workingDir=%2Fp", 10));
        tracker.closing("diff-toolu_1").await;
        tracker.closing("unknown").await;
        assert_eq!(routes(&tracker), ["sessions/a?workingDir=%2Fp"]);
        assert!(
            !dir.path().join(FILE_NAME).exists(),
            "no write for a window that is not in the file"
        );
    }

    #[tokio::test]
    async fn a_maximized_or_minimized_window_keeps_its_last_normal_place() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker(&dir);
        tracker.observe("main", facts("sessions/a?workingDir=%2Fp", 100));
        // Maximized: the screen's size is reported, the normal place is kept.
        tracker.observe(
            "main",
            WindowFacts {
                route: "sessions/a?workingDir=%2Fp".into(),
                geometry: Some(Geometry {
                    x: -8,
                    y: -8,
                    width: 1936,
                    height: 1056,
                }),
                maximized: true,
                minimized: false,
            },
        );
        let (_, window) = tracker.windows().remove(0);
        assert!(window.maximized);
        assert_eq!(window.geometry, Some(geometry(100, 1280)));
        // Minimized while maximized: no geometry is reported at all.
        tracker.observe(
            "main",
            WindowFacts {
                route: "sessions/a?workingDir=%2Fp".into(),
                geometry: None,
                maximized: true,
                minimized: true,
            },
        );
        assert_eq!(tracker.windows()[0].1.geometry, Some(geometry(100, 1280)));
        // Minimized from the normal state.
        tracker.observe(
            "main",
            WindowFacts {
                route: "sessions/a?workingDir=%2Fp".into(),
                geometry: None,
                maximized: false,
                minimized: true,
            },
        );
        assert!(!tracker.windows()[0].1.maximized);
        assert_eq!(tracker.windows()[0].1.geometry, Some(geometry(100, 1280)));
        // Restored and moved: the new normal place.
        tracker.observe("main", facts("sessions/a?workingDir=%2Fp", 250));
        assert_eq!(tracker.windows()[0].1.geometry, Some(geometry(250, 1280)));
    }

    #[tokio::test]
    async fn a_window_first_seen_maximized_is_saved_with_what_is_known() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker(&dir);
        tracker.observe(
            "main",
            WindowFacts {
                route: "sessions/a?workingDir=%2Fp".into(),
                geometry: Some(geometry(0, 1920)),
                maximized: true,
                minimized: false,
            },
        );
        assert_eq!(tracker.windows()[0].1.geometry, Some(geometry(0, 1920)));
        // Minimized and never seen otherwise: no geometry rather than a made-up one.
        tracker.observe(
            "w-2",
            WindowFacts {
                route: "sessions/new?workingDir=%2Fp".into(),
                geometry: None,
                maximized: false,
                minimized: true,
            },
        );
        assert_eq!(tracker.windows()[1].1.geometry, None);
    }

    #[tokio::test]
    async fn a_burst_of_changes_is_written_once_after_the_last_of_them() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker(&dir);
        let file = dir.path().join(FILE_NAME);
        // A drag: a move every 10 ms, for longer than the delay.
        for x in 0..12 {
            tracker.observe("main", facts("sessions/a?workingDir=%2Fp", x * 10));
            tokio::time::sleep(Duration::from_millis(10)).await;
            assert!(!file.exists(), "nothing is written while it keeps changing");
        }
        tokio::time::sleep(DELAY * 4).await;
        let written: Value =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(written["windows"][0]["x"], 110, "the last place wins");
    }

    #[tokio::test]
    async fn a_repeated_report_of_the_same_facts_schedules_no_write() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker(&dir);
        tracker.observe("main", facts("sessions/a?workingDir=%2Fp", 10));
        tokio::time::sleep(DELAY * 4).await;
        let file = dir.path().join(FILE_NAME);
        assert!(file.exists());
        std::fs::remove_file(&file).unwrap();
        // A Focused event with nothing new.
        tracker.observe("main", facts("sessions/a?workingDir=%2Fp", 10));
        tokio::time::sleep(DELAY * 4).await;
        assert!(!file.exists());
    }

    #[tokio::test]
    async fn seeded_windows_are_listed_before_any_event_and_a_failed_one_is_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker(&dir);
        let saved = SavedWindow {
            route: "sessions/a?workingDir=%2Fp".into(),
            geometry: Some(geometry(10, 1000)),
            maximized: true,
            minimized: false,
        };
        tracker.seed("main", saved.clone());
        tracker.seed(
            "w-2",
            SavedWindow {
                route: "settings".into(),
                ..saved.clone()
            },
        );
        assert_eq!(tracker.windows()[0].1, saved);
        tracker.forget("w-2");
        assert_eq!(routes(&tracker), ["sessions/a?workingDir=%2Fp"]);
        tracker.flush().await;
        assert_eq!(on_disk(&dir).await, ["sessions/a?workingDir=%2Fp"]);
    }

    #[tokio::test]
    async fn observe_all_updates_every_window_with_one_write() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker(&dir);
        tracker.observe_all([
            ("main".to_owned(), facts("sessions/a?workingDir=%2Fp", 10)),
            ("w-2".to_owned(), facts("sessions/b?workingDir=%2Fp", 20)),
            ("diff-1".to_owned(), facts("diff/1", 30)),
        ]);
        assert_eq!(
            routes(&tracker),
            ["sessions/a?workingDir=%2Fp", "sessions/b?workingDir=%2Fp"]
        );
        tokio::time::sleep(DELAY * 4).await;
        assert_eq!(
            on_disk(&dir).await,
            ["sessions/a?workingDir=%2Fp", "sessions/b?workingDir=%2Fp"]
        );
    }

    /// A refresh function over a list the test changes, standing in for the windows.
    fn windows_say(
        tracker: &WindowTracker,
        facts: &Arc<Mutex<Vec<(String, WindowFacts)>>>,
    ) -> Arc<std::sync::atomic::AtomicUsize> {
        let reads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (facts, counter) = (Arc::clone(facts), Arc::clone(&reads));
        tracker.set_refresh(Arc::new(move || {
            counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            facts.lock().unwrap().clone()
        }));
        reads
    }

    #[tokio::test]
    async fn the_windows_are_read_when_the_timer_fires_not_when_something_happens_to_them() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker(&dir);
        let facts = Arc::new(Mutex::new(vec![(
            "main".to_owned(),
            facts("sessions/a?workingDir=%2Fp", 10),
        )]));
        let reads = windows_say(&tracker, &facts);
        let file = dir.path().join(FILE_NAME);

        // A burst of reports: nothing is read and nothing is written while it lasts.
        for _ in 0..5 {
            tracker.touch();
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(reads.load(std::sync::atomic::Ordering::SeqCst), 0);
        assert!(!file.exists());

        // The state the windows settle in is what is written (it changed meanwhile).
        *facts.lock().unwrap() = vec![(
            "main".to_owned(),
            facts_of("sessions/b?workingDir=%2Fp", 99),
        )];
        tokio::time::sleep(DELAY * 4).await;
        assert_eq!(
            reads.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "one read per burst"
        );
        let written: Value =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(written["windows"][0]["route"], "sessions/b?workingDir=%2Fp");
        assert_eq!(written["windows"][0]["x"], 99);
    }

    // A window being maximized reports its new place (the screen's) before it reports that it is
    // maximized. Read at the moment of the report, that place would replace the normal one; read when
    // the timer fires, both are settled.
    #[tokio::test]
    async fn a_window_that_is_maximized_keeps_its_normal_place_in_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker(&dir);
        let facts = Arc::new(Mutex::new(vec![(
            "main".to_owned(),
            facts("sessions/a?workingDir=%2Fp", 100),
        )]));
        windows_say(&tracker, &facts);
        let file = dir.path().join(FILE_NAME);
        tracker.touch();
        tokio::time::sleep(DELAY * 4).await;

        *facts.lock().unwrap() = vec![(
            "main".to_owned(),
            WindowFacts {
                route: "sessions/a?workingDir=%2Fp".into(),
                geometry: Some(Geometry {
                    x: -9,
                    y: -9,
                    width: 3840,
                    height: 2071,
                }),
                maximized: true,
                minimized: false,
            },
        )];
        tracker.touch();
        tokio::time::sleep(DELAY * 4).await;
        let written: Value =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(written["windows"][0]["maximized"], true);
        assert_eq!(written["windows"][0]["x"], 100);
        assert_eq!(written["windows"][0]["width"], 1280);
    }

    #[tokio::test]
    async fn a_window_closed_while_a_timer_waits_is_not_put_back_by_it() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker_without_timers(&dir);
        let facts = Arc::new(Mutex::new(vec![
            ("main".to_owned(), facts("sessions/a?workingDir=%2Fp", 10)),
            ("w-2".to_owned(), facts("sessions/b?workingDir=%2Fp", 20)),
        ]));
        windows_say(&tracker, &facts);
        tracker.observe_all(facts.lock().unwrap().clone());
        tracker.touch();
        // The timer of that change fires and starts reading the windows ...
        let timer = {
            let mut state = tracker.inner.state();
            state.waiting = false;
            state.generation
        };
        // ... the user closes w-2 and the grace period ends, while w-2 is still among the windows
        // that read can see (it is being closed) ...
        tracker.closing("w-2").await;
        end_grace(&tracker).await;
        // ... and the read comes back with it: the facts are dropped, w-2 stays out.
        tracker.inner.refresh_and_write(timer).await;
        assert_eq!(on_disk(&dir).await, ["sessions/a?workingDir=%2Fp"]);
        assert_eq!(routes(&tracker), ["sessions/a?workingDir=%2Fp"]);
        // Then the window is gone, and the timer the end of the period armed reads the windows that
        // are open: w-2 is not among them.
        facts.lock().unwrap().retain(|(label, _)| label != "w-2");
        fire_the_waiting_timer(&tracker).await;
        assert_eq!(on_disk(&dir).await, ["sessions/a?workingDir=%2Fp"]);
        assert_eq!(routes(&tracker), ["sessions/a?workingDir=%2Fp"]);
    }

    #[tokio::test]
    async fn keys_of_the_file_that_are_not_ours_survive_the_writes() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(FILE_NAME);
        std::fs::write(&file, r#"{"version":1,"windows":[],"future":{"a":1}}"#).unwrap();
        let tracker = tracker(&dir);
        tracker.observe("main", facts("sessions/a?workingDir=%2Fp", 10));
        tracker.save_now().await;
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(saved["future"], serde_json::json!({ "a": 1 }));
        assert_eq!(saved["windows"][0]["route"], "sessions/a?workingDir=%2Fp");
    }

    /// The save before an update marks the file, and a window event between it and the end of the
    /// process (the installer's own window takes the focus) must not take the mark out again. A
    /// minimized window is written down as one.
    #[tokio::test]
    async fn the_save_for_an_update_marks_the_file_for_every_later_write_of_this_run() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker(&dir);
        tracker.observe("main", facts("sessions/a?workingDir=%2Fp", 10));
        tracker.observe(
            "w-2",
            WindowFacts {
                minimized: true,
                geometry: None,
                ..facts("board", 0)
            },
        );
        tracker.save_for_update().await;
        let loaded = load(&dir.path().join(FILE_NAME)).await;
        assert!(loaded.after_update);
        assert!(!loaded.windows[0].minimized);
        assert!(loaded.windows[1].minimized);

        tracker.observe("main", facts("sessions/a?workingDir=%2Fp", 300));
        tokio::time::sleep(DELAY * 3).await;
        let loaded = load(&dir.path().join(FILE_NAME)).await;
        assert_eq!(
            loaded.windows[0].geometry.unwrap().x,
            300,
            "the move was written"
        );
        assert!(loaded.after_update, "and the mark stayed");

        // The next run's tracker writes without it.
        let next = tracker_with_grace(&dir, GRACE);
        next.observe("main", facts("sessions/a?workingDir=%2Fp", 300));
        next.save_now().await;
        assert!(!load(&dir.path().join(FILE_NAME)).await.after_update);
    }

    // --- a close against the debounce (the interleavings are injected, nothing here sleeps) --------

    /// A timer that took its snapshot, and waits for its turn at the file while a close goes first,
    /// must not write its older list over the newer one.
    #[tokio::test]
    async fn a_slow_timer_cannot_write_its_older_list_over_a_newer_one() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker_without_timers(&dir);
        three(&tracker);
        // The timer of the last change: it has passed its generation check and holds a snapshot of
        // all three windows.
        let timer_generation = tracker.inner.state().generation;
        let (reached, release) = (
            Arc::new(tokio::sync::Notify::new()),
            Arc::new(tokio::sync::Notify::new()),
        );
        {
            let (reached, release) = (Arc::clone(&reached), Arc::clone(&release));
            *tracker.inner.pause_before_file.lock().unwrap() = Some(Arc::new(move |generation| {
                let (reached, release) = (Arc::clone(&reached), Arc::clone(&release));
                Box::pin(async move {
                    // Only the timer waits; the writes of the close go straight through.
                    if generation == timer_generation {
                        reached.notify_one();
                        release.notified().await;
                    }
                })
            }));
        }
        let inner = Arc::clone(&tracker.inner);
        let timer = tokio::spawn(async move { inner.refresh_and_write(timer_generation).await });
        reached.notified().await;

        // Meanwhile w-2 is closed and its grace period ends: the newer list has two windows.
        tracker.closing("w-2").await;
        end_grace(&tracker).await;
        assert_eq!(on_disk(&dir).await, [A, SETTINGS]);

        // The timer gets its turn at the file with its list of three, and the file refuses it.
        release.notify_one();
        timer.await.unwrap();
        assert_eq!(on_disk(&dir).await, [A, SETTINGS]);
        assert_eq!(routes(&tracker), [A, SETTINGS]);
    }

    /// The same, the other way round: when the timer's write goes first, the newer one still lands.
    #[tokio::test]
    async fn an_older_list_written_first_is_replaced_by_the_newer_one() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker_without_timers(&dir);
        three(&tracker);
        let timer_generation = tracker.inner.state().generation;
        tracker.inner.refresh_and_write(timer_generation).await;
        assert_eq!(on_disk(&dir).await, [A, NEW, SETTINGS]);

        tracker.closing("w-2").await;
        end_grace(&tracker).await;
        assert_eq!(on_disk(&dir).await, [A, SETTINGS]);
    }

    /// The timer's snapshot is taken under the lock of its generation check: a timer whose generation
    /// is no longer the newest takes none, and writes nothing.
    #[tokio::test]
    async fn a_timer_that_is_not_the_newest_takes_no_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker_without_timers(&dir);
        three(&tracker);
        let stale = tracker.inner.state().generation;
        tracker.touch();
        assert!(tracker.inner.fold_facts(stale, Vec::new()).is_none());
        tracker.inner.refresh_and_write(stale).await;
        assert!(!dir.path().join(FILE_NAME).exists());
    }

    /// A timer that read the windows before a close has them in its facts. Merging those would put
    /// the closed window back: the close moved the generation on, so they are dropped.
    #[tokio::test]
    async fn a_timer_that_read_the_windows_before_a_close_cannot_put_the_window_back() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker_without_timers(&dir);
        three(&tracker);
        let read_at = tracker.inner.state().generation;
        let stale_facts = vec![
            ("main".to_owned(), facts("sessions/a?workingDir=%2Fp", 10)),
            ("w-2".to_owned(), facts("sessions/new?workingDir=%2Fp", 20)),
            (
                "settings".to_owned(),
                facts("settings/model?workingDir=%2Fp", 30),
            ),
        ];

        tracker.closing("w-2").await;
        end_grace(&tracker).await;
        assert_eq!(routes(&tracker), [A, SETTINGS]);

        assert!(tracker.inner.fold_facts(read_at, stale_facts).is_none());
        assert_eq!(routes(&tracker), [A, SETTINGS], "w-2 stays out");
    }

    /// The removal of a window and the move of the generation are one lock: nothing, a timer's merge
    /// included, can come between them. Looked at from inside: the state is locked when the hook runs.
    #[tokio::test]
    async fn the_end_of_the_grace_period_removes_the_window_and_moves_the_generation_under_one_lock(
    ) {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker_without_timers(&dir);
        three(&tracker);
        let (held, calls) = (
            Arc::new(std::sync::atomic::AtomicBool::new(false)),
            Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        );
        {
            let (inner, held, calls) = (
                Arc::downgrade(&tracker.inner),
                Arc::clone(&held),
                Arc::clone(&calls),
            );
            *tracker.inner.in_expiry.lock().unwrap() = Some(Arc::new(move || {
                let inner = inner.upgrade().expect("the tracker is alive");
                // The window is out of the list already ...
                held.store(
                    inner.state.try_lock().is_err(),
                    std::sync::atomic::Ordering::SeqCst,
                );
                calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }));
        }
        tracker.closing("w-2").await;
        let before = tracker.inner.state().generation;
        end_grace(&tracker).await;

        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        // ... and the lock is still held when the generation is about to move.
        assert!(held.load(std::sync::atomic::Ordering::SeqCst));
        assert_eq!(routes(&tracker), [A, SETTINGS]);
        assert!(tracker.inner.state().generation > before);
    }

    /// `save_now` is one lock too: it cancels what waits, moves the generation on and takes the
    /// snapshot together, so a timer cannot slip in with older facts.
    #[tokio::test]
    async fn save_now_moves_the_generation_on_so_that_an_older_timer_is_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker_without_timers(&dir);
        three(&tracker);
        let stale = tracker.inner.state().generation;
        tracker.save_now().await;
        assert!(tracker.inner.state().generation > stale);
        assert!(tracker.inner.fold_facts(stale, Vec::new()).is_none());
        assert!(!tracker.inner.state().waiting);
    }

    // --- a change reported shortly before a grace period ends (r7c finding L6) --------------------

    /// What the debounce timer does when it fires, for the one that is the newest if there is one:
    /// the timer armed by the last change that nothing has written since. (`waiting` is exactly
    /// "such a timer exists": a change sets it and arms the timer, and a write that moves the
    /// generation on clears it.)
    async fn fire_the_waiting_timer(tracker: &WindowTracker) {
        let generation = {
            let mut state = tracker.inner.state();
            if !state.waiting {
                return;
            }
            state.waiting = false;
            state.generation
        };
        tracker.inner.refresh_and_write(generation).await;
    }

    /// The windows that are open once `w-2` is closed, the settings window at `settings_x`.
    fn two_windows_open(settings_x: i32) -> Refresh {
        Arc::new(move || {
            vec![
                ("main".to_owned(), facts(A, 10)),
                ("settings".to_owned(), facts(SETTINGS, settings_x)),
            ]
        })
    }

    async fn x_of_each_window_on_disk(dir: &tempfile::TempDir) -> Vec<i32> {
        load(&dir.path().join(FILE_NAME))
            .await
            .windows
            .iter()
            .map(|window| window.geometry.unwrap().x)
            .collect()
    }

    /// The control: when the timer fires after the close and nothing in between moved the
    /// generation on, the move reaches the file. This is the case that always worked.
    #[tokio::test]
    async fn a_move_reaches_the_file_when_its_timer_fires() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker_without_timers(&dir);
        three(&tracker);
        tracker.closing("w-2").await;
        end_grace(&tracker).await;
        tracker.set_refresh(two_windows_open(777));
        tracker.touch();
        fire_the_waiting_timer(&tracker).await;
        tracker.flush().await;
        assert_eq!(x_of_each_window_on_disk(&dir).await, [10, 777]);
    }

    /// The finding: the grace period of a closed window ends between a move and the move's timer.
    /// The end of the period takes a snapshot of its own, which moves the generation on, so the timer
    /// of the move ends without reading the windows, and nothing else would write the move.
    #[tokio::test]
    async fn a_move_reported_just_before_the_grace_period_ends_reaches_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker_without_timers(&dir);
        three(&tracker);
        tracker.closing("w-2").await;
        tracker.set_refresh(two_windows_open(777));
        // The user moves the settings window: the timer is armed.
        tracker.touch();
        let timer_of_the_move = tracker.inner.state().generation;
        // The grace period of w-2 ends before that timer fires.
        end_grace(&tracker).await;
        assert_eq!(on_disk(&dir).await, [A, SETTINGS], "w-2 left the list");

        // The timer of the move fires (and finds it is not the newest) ...
        tracker.inner.refresh_and_write(timer_of_the_move).await;
        // ... the one the end of the period armed fires, and then the process is killed: nothing
        // here flushes the list, only the file is what is left.
        fire_the_waiting_timer(&tracker).await;
        assert_eq!(
            x_of_each_window_on_disk(&dir).await,
            [10, 777],
            "the move of the settings window is on disk"
        );
        assert_eq!(on_disk(&dir).await, [A, SETTINGS], "w-2 stays out");
    }

    /// The re-armed timer reads only the windows that are open (the refresh here lists two, and
    /// `w-2`, the one that was closed, is not among them): after it fires, `w-2` is neither in the
    /// list nor in the file. The refresh never lists `w-2` here, so the test does not show what the
    /// timer would do with a closed window that a refresh still listed.
    #[tokio::test]
    async fn the_timer_armed_by_the_end_of_the_period_does_not_bring_the_closed_window_back() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker_without_timers(&dir);
        three(&tracker);
        tracker.closing("w-2").await;
        tracker.set_refresh(two_windows_open(31));
        tracker.touch();
        end_grace(&tracker).await;
        fire_the_waiting_timer(&tracker).await;
        assert_eq!(routes(&tracker), [A, SETTINGS]);
        assert_eq!(on_disk(&dir).await, [A, SETTINGS]);
    }

    /// The end of a period that removed a window always arms a timer, even with no change waiting:
    /// a timer that is reading the windows has cleared `waiting`, so "nothing waits" does not mean
    /// "no timer is in flight". The extra read costs one write at most.
    #[tokio::test]
    async fn the_end_of_a_period_that_removed_a_window_always_arms_a_timer() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker_without_timers(&dir);
        three(&tracker);
        tracker.closing("w-2").await;
        assert!(!tracker.inner.state().waiting, "nothing is waiting yet");
        let before = tracker.inner.state().generation;
        end_grace(&tracker).await;
        assert!(
            tracker.inner.state().waiting,
            "the end armed a timer, in case one was reading the windows"
        );
        assert_eq!(
            tracker.inner.state().generation,
            before + 2,
            "the period's own snapshot, and the arming of the timer"
        );
    }

    /// A period that removed nothing (a burst, a cancelled removal, a stale timer) arms nothing: it
    /// wrote nothing, so no timer was made obsolete.
    #[tokio::test]
    async fn a_period_that_removed_nothing_arms_no_timer() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker_without_timers(&dir);
        three(&tracker);
        tracker.closing("w-2").await;
        let stale = tracker.inner.state().grace_generation;
        tracker.save_now().await; // cancels the removal
        let before = tracker.inner.state().generation;
        tracker.inner.grace_elapsed(stale).await;
        assert!(!tracker.inner.state().waiting);
        assert_eq!(tracker.inner.state().generation, before);
        assert_eq!(on_disk(&dir).await, [A, NEW, SETTINGS]);
    }

    /// The remaining race of the finding: the timer of a move has fired (it has cleared `waiting`)
    /// and is reading the windows when the grace period of a closed window ends. The end of the
    /// period saw no change waiting, so it armed nothing, and its snapshot moved the generation on,
    /// so the facts the timer read were dropped: the move stayed out of the file.
    #[tokio::test]
    async fn a_move_whose_timer_is_reading_the_windows_when_the_period_ends_reaches_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker_without_timers(&dir);
        three(&tracker);
        tracker.closing("w-2").await;
        tracker.set_refresh(two_windows_open(777));
        tracker.touch();
        // The timer fires: what `schedule`'s task does before `refresh_and_write`.
        let generation = {
            let mut state = tracker.inner.state();
            state.waiting = false;
            state.generation
        };
        // While its refresh runs, the grace period of w-2 ends.
        end_grace(&tracker).await;
        // The refresh comes back and is folded (and dropped: the generation moved on); then the
        // timer that is waiting fires; then the process is killed.
        tracker.inner.refresh_and_write(generation).await;
        fire_the_waiting_timer(&tracker).await;
        assert_eq!(on_disk(&dir).await, [A, SETTINGS], "w-2 stays out");
        assert_eq!(
            x_of_each_window_on_disk(&dir).await,
            [10, 777],
            "the move of the settings window is on disk"
        );
    }

    /// The timer the end of a period armed is obsolete when the updater's save comes first, and
    /// then writes nothing stale.
    #[tokio::test]
    async fn the_timer_armed_by_the_end_of_the_period_is_obsolete_after_save_now() {
        let dir = tempfile::tempdir().unwrap();
        let tracker = tracker_without_timers(&dir);
        three(&tracker);
        tracker.closing("w-2").await;
        tracker.set_refresh(two_windows_open(555));
        tracker.touch();
        end_grace(&tracker).await;
        assert!(
            tracker.inner.state().waiting,
            "the end of the period armed a timer"
        );
        let rearmed = tracker.inner.state().generation;
        // The updater's save comes before the armed timer fires: it writes the list as it is.
        tracker.save_now().await;
        // The timer fires late and finds a newer generation: it writes nothing.
        tracker.inner.refresh_and_write(rearmed).await;
        assert_eq!(on_disk(&dir).await, [A, SETTINGS]);
        assert!(!tracker.inner.state().waiting);
    }

    /// The same with the real timers and no hand in the order of things: a close, then a move in the
    /// last part of its grace period. The file gets the move, and the closed window stays out.
    #[tokio::test]
    async fn a_move_in_the_last_part_of_a_real_grace_period_is_written() {
        let dir = tempfile::tempdir().unwrap();
        // The move comes 150 ms into a 300 ms period, and its timer would fire at 550 ms.
        let tracker = WindowTracker::with_timing(
            dir.path().join(FILE_NAME),
            Handle::current(),
            Duration::from_millis(400),
            Duration::from_millis(300),
        );
        three(&tracker);
        tracker.set_refresh(two_windows_open(777));
        tracker.closing("w-2").await;
        tokio::time::sleep(Duration::from_millis(150)).await;
        tracker.touch();

        let file = dir.path().join(FILE_NAME);
        until(|| {
            std::fs::read_to_string(&file)
                .ok()
                .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                .is_some_and(|saved| {
                    saved["windows"]
                        .as_array()
                        .is_some_and(|windows| windows.len() == 2 && windows[1]["x"] == 777)
                })
        })
        .await;
        assert_eq!(on_disk(&dir).await, [A, SETTINGS]);
    }
}
