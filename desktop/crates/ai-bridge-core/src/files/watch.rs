//! Watching one file for content changes (the review-base warning, #359).
//!
//! Ports `BrowserBridge.watchFile` (`backend/src/bridge/browser-bridge.ts`) and its tests
//! (`browser-bridge-watch-file.test.ts`). The desktop app has no host that publishes save events,
//! so it watches the file itself; [`crate::Host::watch_file`] is implemented on top of this by
//! `DesktopHost`. It is not a no-op: noticing that a file changed matters as much on the desktop
//! as it did in the IDE.
//!
//! The **parent directory** is watched, not the file:
//!
//! * watching a path that does not exist fails, and a Write creating a new file is exactly that
//!   case: the review exists before the file does;
//! * an editor that saves by renaming a temp file over the target leaves a watch on the file
//!   itself attached to the replaced inode.
//!
//! A directory reports every entry in it, so events are filtered by name before anything is read.
//! File systems send more than one event for a single save, and send them for metadata changes
//! too, so the content is compared with what was last seen before the caller is told. A save that
//! rewrote identical bytes does not interrupt a review that is still valid.
//!
//! Best effort by contract: a platform that refuses, or a parent directory that does not exist,
//! gets no warning rather than an error (the approval gate is what protects the file).

use crate::host::{FileChanged, WatchHandle};
use notify::{Event, EventKind, RecursiveMode, Watcher};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Windows and macOS file systems are case-insensitive, and the name an event reports can differ
/// in case from the one the review stored.
const FOLD_CASE: bool = cfg!(any(windows, target_os = "macos"));

fn same_name(candidate: &OsStr, wanted: &OsStr) -> bool {
    if FOLD_CASE {
        candidate.to_string_lossy().to_lowercase() == wanted.to_string_lossy().to_lowercase()
    } else {
        candidate == wanted
    }
}

/// Whether an event may be about `name`: one of its paths is that file, or it names no path at
/// all (then any event might be ours).
fn concerns(event: &Event, name: &OsStr) -> bool {
    event.paths.is_empty()
        || event
            .paths
            .iter()
            .any(|p| p.file_name().is_some_and(|n| same_name(n, name)))
}

/// Watch `path`; `on_changed` runs (on a watcher thread) each time its content differs from the
/// last content seen. Dropping the returned handle stops the watch; no call comes after that.
///
/// A file that cannot be read when the watch starts (a Write creating a new file) counts as
/// "nothing seen yet", so its creation is a change.
pub fn watch_file_content(path: PathBuf, on_changed: FileChanged) -> WatchHandle {
    let Some(name) = path.file_name().map(OsStr::to_os_string) else {
        tracing::warn!(path = %path.display(), "could not watch a path with no file name");
        return WatchHandle::inert();
    };
    let dir = watched_directory(&path);

    let last_seen: Arc<Mutex<Option<Vec<u8>>>> = Arc::new(Mutex::new(std::fs::read(&path).ok()));
    let closed = Arc::new(AtomicBool::new(false));

    let handler = {
        let (path, closed, last_seen) = (path.clone(), Arc::clone(&closed), Arc::clone(&last_seen));
        move |result: notify::Result<Event>| {
            if closed.load(Ordering::SeqCst) {
                return;
            }
            let event = match result {
                Ok(event) => event,
                Err(error) => {
                    tracing::warn!(path = %path.display(), %error, "file watch error");
                    return;
                }
            };
            if matches!(event.kind, EventKind::Access(_)) || !concerns(&event, &name) {
                return;
            }
            // Deleted or briefly replaced mid-save: the approval gate reads the file itself and
            // will report it properly. Guessing here would fire on every editor that saves by
            // rename.
            let Ok(current) = std::fs::read(&path) else {
                return;
            };
            let changed = {
                let mut seen = last_seen.lock().unwrap_or_else(|p| p.into_inner());
                if closed.load(Ordering::SeqCst) || seen.as_deref() == Some(current.as_slice()) {
                    false
                } else {
                    *seen = Some(current);
                    true
                }
            };
            if changed {
                on_changed();
            }
        }
    };

    let started = notify::recommended_watcher(handler).and_then(|mut watcher| {
        watcher
            .watch(&dir, RecursiveMode::NonRecursive)
            .map(|()| watcher)
    });
    match started {
        Ok(watcher) => WatchHandle::new(move || {
            closed.store(true, Ordering::SeqCst);
            drop(watcher);
        }),
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "could not watch the file");
            WatchHandle::inert()
        }
    }
}

/// The directory a watch on `path` observes: its parent, or the current directory for a bare name.
pub fn watched_directory(path: &Path) -> PathBuf {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::time::{Duration, Instant};

    /// Long enough for any further event of an already finished write to arrive.
    async fn settle() {
        tokio::time::sleep(Duration::from_millis(400)).await;
    }

    struct Probe {
        count: Arc<AtomicUsize>,
    }

    impl Probe {
        fn new() -> (Self, FileChanged) {
            let count = Arc::new(AtomicUsize::new(0));
            let callback: FileChanged = {
                let count = Arc::clone(&count);
                Arc::new(move || {
                    count.fetch_add(1, Ordering::SeqCst);
                })
            };
            (Self { count }, callback)
        }

        fn calls(&self) -> usize {
            self.count.load(Ordering::SeqCst)
        }

        /// Wait (up to 5 s) until the callback has run `times` times.
        async fn reaches(&self, times: usize) {
            let deadline = Instant::now() + Duration::from_secs(5);
            while self.calls() < times {
                assert!(
                    Instant::now() < deadline,
                    "expected {times} calls, saw {}",
                    self.calls()
                );
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
    }

    fn target(dir: &tempfile::TempDir) -> PathBuf {
        dir.path().join("config.txt")
    }

    /// Put `content` in `path` in one step, the way an editor that saves safely does: a sibling
    /// file is written and renamed over it.
    ///
    /// `std::fs::write` truncates the file first and fills it afterwards, and a watcher that wakes
    /// up in between reads an EMPTY file: a real, different content that nobody wrote, reported as
    /// a change (twice, once for the empty file and once for the text). These tests count the
    /// reports, so they must not be able to see the gap.
    fn save(path: &Path, content: &str) {
        let sibling = path.with_extension("partial");
        std::fs::write(&sibling, content).unwrap();
        std::fs::rename(&sibling, path).unwrap();
    }

    #[tokio::test]
    async fn reports_a_file_that_did_not_exist_when_the_watch_started_once_it_is_created() {
        let dir = tempfile::tempdir().unwrap();
        let (probe, callback) = Probe::new();
        let _watch = watch_file_content(target(&dir), callback);

        save(&target(&dir), "created\n");

        probe.reaches(1).await;
        // Several events may follow one create; the content comparison keeps it at one.
        settle().await;
        assert_eq!(probe.calls(), 1);
    }

    #[tokio::test]
    async fn reports_a_later_change_to_a_file_created_after_the_watch_started() {
        let dir = tempfile::tempdir().unwrap();
        let (probe, callback) = Probe::new();
        let _watch = watch_file_content(target(&dir), callback);
        save(&target(&dir), "created\n");
        probe.reaches(1).await;
        settle().await;

        save(&target(&dir), "edited\n");

        probe.reaches(2).await;
    }

    #[tokio::test]
    async fn stays_quiet_for_identical_bytes_and_reports_different_bytes() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(target(&dir), "same\n").unwrap();
        let (probe, callback) = Probe::new();
        let _watch = watch_file_content(target(&dir), callback);

        save(&target(&dir), "same\n");
        settle().await;
        assert_eq!(probe.calls(), 0);

        save(&target(&dir), "different\n");
        probe.reaches(1).await;
    }

    #[tokio::test]
    async fn is_not_fooled_by_a_sibling_file_changing() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(target(&dir), "mine\n").unwrap();
        let (probe, callback) = Probe::new();
        let _watch = watch_file_content(target(&dir), callback);

        let other = dir.path().join("other.txt");
        std::fs::write(&other, "one\n").unwrap();
        std::fs::write(&other, "two\n").unwrap();
        settle().await;
        assert_eq!(probe.calls(), 0);

        // The watch is still alive for its own file afterwards.
        save(&target(&dir), "mine, edited\n");
        probe.reaches(1).await;
    }

    #[tokio::test]
    async fn does_not_report_a_sibling_that_appears_while_the_file_is_still_missing() {
        let dir = tempfile::tempdir().unwrap();
        let (probe, callback) = Probe::new();
        let _watch = watch_file_content(target(&dir), callback);

        std::fs::write(dir.path().join("other.txt"), "one\n").unwrap();
        settle().await;

        assert_eq!(probe.calls(), 0);
    }

    #[tokio::test]
    async fn survives_an_editor_that_saves_by_renaming_a_temp_file_over_the_target() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(target(&dir), "before\n").unwrap();
        let (probe, callback) = Probe::new();
        let _watch = watch_file_content(target(&dir), callback);

        // A watch on the file itself would have been left on the replaced inode.
        let temp = dir.path().join("config.txt.tmp");
        std::fs::write(&temp, "after\n").unwrap();
        std::fs::rename(&temp, target(&dir)).unwrap();
        probe.reaches(1).await;
        settle().await;
        assert_eq!(probe.calls(), 1);

        save(&target(&dir), "after, again\n");
        probe.reaches(2).await;
    }

    #[tokio::test]
    async fn does_not_call_back_after_the_handle_is_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let (probe, callback) = Probe::new();
        let watch = watch_file_content(target(&dir), callback);

        drop(watch);
        std::fs::write(target(&dir), "too late\n").unwrap();
        settle().await;

        assert_eq!(probe.calls(), 0);
    }

    #[tokio::test]
    async fn a_missing_parent_directory_gives_a_harmless_inert_handle() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("no-such-dir").join("file.txt");
        let (probe, callback) = Probe::new();

        let watch = watch_file_content(missing.clone(), callback);
        drop(watch); // stopping an inert handle does nothing
        assert_eq!(probe.calls(), 0);

        // Creating the directory afterwards does not resurrect the watch.
        std::fs::create_dir(dir.path().join("no-such-dir")).unwrap();
        std::fs::write(&missing, "late\n").unwrap();
        settle().await;
        assert_eq!(probe.calls(), 0);
    }

    #[test]
    fn the_watched_directory_is_the_parent_of_the_file() {
        assert_eq!(
            watched_directory(Path::new("/a/b/c.txt")),
            PathBuf::from("/a/b")
        );
        assert_eq!(watched_directory(Path::new("c.txt")), PathBuf::from("."));
    }

    #[test]
    fn event_names_are_matched_the_way_the_file_system_spells_them() {
        let name = OsStr::new("Config.txt");
        assert!(same_name(OsStr::new("Config.txt"), name));
        assert_eq!(same_name(OsStr::new("config.TXT"), name), FOLD_CASE);
        assert!(!same_name(OsStr::new("other.txt"), name));
    }
}
