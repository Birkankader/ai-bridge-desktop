//! Notice when the account the Claude CLI is signed in with changes (`CLI_ACCOUNT_CHANGED`).
//!
//! Ports `backend/src/core/features/cliAccountWatch.ts` and its tests
//! (`features/__tests__/cliAccountWatch.test.ts`); [`account`] holds the part of
//! `features/live-credentials.ts` the GUI needs.
//!
//! A login, logout or account switch - `claude auth login` or `/login` in a terminal - rewrites the
//! `oauthAccount` entry of the CLI's global config file (`.claude.json`). The CLI rewrites that file
//! far more often than that, so only a change of the account it names counts. The change makes the
//! catalogue loaded under the previous account (models, commands) stale, so the owner of the watch
//! ([`crate::Services`]) forgets it and tells every window to load it again.
//!
//! This replaced running `claude auth status` from every open page at startup and on every window
//! focus, which nothing showed and which served only this check. Best effort: a change this misses
//! leaves the catalogue to its next load (the 30-second cache of `load_cli_config`, or `/reload`).
//!
//! The app watches the file itself, as it does the CLI's settings files: the file belongs to the CLI
//! on this machine, not to a project. The **directory** is watched, not the file, because the CLI may
//! replace the file by renaming a new one over it, and a watch on the file would stay on the
//! replaced one. Events are debounced (the CLI's write makes several), then the file is read and its
//! account compared with the last one seen.
//!
//! A file is watched once however often it is named: every catalogue load names the file of its
//! config directory, and a project may use its own (`CLAUDE_CONFIG_DIR`).

pub mod account;

pub use account::{global_config_file, read_signed_in_account, signed_in_from_text, SignedIn};

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;
use tokio::runtime::Handle;
use tokio::task::JoinHandle;

/// `DEBOUNCE_MS`
pub const DEBOUNCE: Duration = Duration::from_millis(500);

/// Windows and macOS file systems are case-insensitive, and the name an event reports can differ in
/// case from the one asked for.
const FOLD_CASE: bool = cfg!(any(windows, target_os = "macos"));

fn same_name(candidate: &OsStr, name: &OsStr) -> bool {
    if FOLD_CASE {
        candidate.to_string_lossy().to_lowercase() == name.to_string_lossy().to_lowercase()
    } else {
        candidate == name
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

type Listener = Arc<dyn Fn() + Send + Sync>;

/// Stops a listener ([`AccountWatch::on_changed`]). Not stopped by being dropped: a listener stays
/// registered until this is used, as the unsubscribe function of Node was.
pub struct Subscription {
    inner: Weak<Inner>,
    id: u64,
}

impl Subscription {
    pub fn unsubscribe(self) {
        if let Some(inner) = self.inner.upgrade() {
            lock(&inner.listeners).retain(|(id, _)| *id != self.id);
        }
    }
}

/// One watched config file.
struct Entry {
    file: PathBuf,
    name: OsString,
    state: Mutex<EntryState>,
    watcher: Mutex<Option<RecommendedWatcher>>,
}

struct EntryState {
    /// The account last read; `None` until a read succeeds (`undefined`).
    account: Option<Option<String>>,
    /// The pending debounce.
    timer: Option<JoinHandle<()>>,
}

struct Inner {
    runtime: Handle,
    debounce: Duration,
    /// Whether to ask the file system for events. Off only in tests that fire their own.
    notify: bool,
    watches: Mutex<HashMap<PathBuf, Arc<Entry>>>,
    listeners: Mutex<Vec<(u64, Listener)>>,
    next_id: Mutex<u64>,
    /// Debounced checks that ran to the end, whatever they concluded. A test that expects a step
    /// to report nothing waits for this to move, so "nothing" is something it has seen happen.
    #[cfg(test)]
    checks_done: std::sync::atomic::AtomicUsize,
}

#[derive(Clone)]
pub struct AccountWatch {
    inner: Arc<Inner>,
}

impl AccountWatch {
    /// Must be called inside a Tokio runtime: the debounce and the reads run on it.
    pub fn new() -> Self {
        Self::with_debounce(DEBOUNCE)
    }

    /// [`AccountWatch::new`] with another debounce (tests shorten it).
    pub fn with_debounce(debounce: Duration) -> Self {
        Self::build(debounce, true)
    }

    fn build(debounce: Duration, notify: bool) -> Self {
        Self {
            inner: Arc::new(Inner {
                runtime: Handle::current(),
                debounce,
                notify,
                watches: Mutex::default(),
                listeners: Mutex::default(),
                next_id: Mutex::new(0),
                #[cfg(test)]
                checks_done: std::sync::atomic::AtomicUsize::new(0),
            }),
        }
    }

    /// Call `listener` whenever a watched file names another account. It runs on a runtime thread;
    /// a panic in it is logged and does not stop the others.
    pub fn on_changed(&self, listener: impl Fn() + Send + Sync + 'static) -> Subscription {
        let id = {
            let mut next = lock(&self.inner.next_id);
            *next += 1;
            *next
        };
        lock(&self.inner.listeners).push((id, Arc::new(listener)));
        Subscription {
            inner: Arc::downgrade(&self.inner),
            id,
        }
    }

    /// Watch the CLI global config file `config_file` for a change of the signed-in account. Once
    /// per file. A directory that cannot be watched is logged and left; the next call tries again.
    pub fn watch(&self, config_file: &Path) {
        let Some(directory) = config_file.parent() else {
            return;
        };
        let Some(name) = config_file.file_name() else {
            return;
        };
        let mut watches = lock(&self.inner.watches);
        if watches.contains_key(config_file) {
            return;
        }

        let entry = Arc::new(Entry {
            file: config_file.to_path_buf(),
            name: name.to_os_string(),
            state: Mutex::new(EntryState {
                account: None,
                timer: None,
            }),
            watcher: Mutex::new(None),
        });

        if self.inner.notify {
            // The callback holds the entry weakly: the entry owns the watcher that owns the callback.
            let (weak_entry, weak_inner) = (Arc::downgrade(&entry), Arc::downgrade(&self.inner));
            let watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
                let (Some(entry), Some(inner)) = (weak_entry.upgrade(), weak_inner.upgrade())
                else {
                    return;
                };
                match event {
                    Ok(event) => Inner::on_event(&inner, &entry, &event),
                    Err(error) => tracing::error!(
                        file = %entry.file.display(),
                        %error,
                        "Stopped watching for account changes"
                    ),
                }
            });
            let mut watcher = match watcher {
                Ok(watcher) => watcher,
                Err(error) => {
                    tracing::error!(file = %config_file.display(), %error, "Could not watch for account changes");
                    return;
                }
            };
            if let Err(error) = watcher.watch(directory, RecursiveMode::NonRecursive) {
                tracing::error!(file = %config_file.display(), %error, "Could not watch for account changes");
                return;
            }
            *lock(&entry.watcher) = Some(watcher);
        }
        watches.insert(config_file.to_path_buf(), Arc::clone(&entry));
        drop(watches);

        // The account it starts from.
        self.inner.runtime.spawn(async move {
            let account = read_signed_in_account(&entry.file).await;
            if account == SignedIn::Unknown {
                return;
            }
            let mut state = lock(&entry.state);
            if state.account.is_none() {
                state.account = Some(account.into_option());
            }
        });
    }

    /// How many files are watched.
    pub fn watching(&self) -> usize {
        lock(&self.inner.watches).len()
    }

    /// Stop every watch (shutdown, tests). Listeners stay registered.
    pub fn stop_all(&self) {
        let entries: Vec<Arc<Entry>> = lock(&self.inner.watches).drain().map(|(_, e)| e).collect();
        for entry in entries {
            if let Some(timer) = lock(&entry.state).timer.take() {
                timer.abort();
            }
            // Dropping the watcher stops it.
            lock(&entry.watcher).take();
        }
    }

    /// The file system told us something about the directory of `config_file`: what the notify
    /// callback does, for tests that fire their own events.
    #[cfg(test)]
    fn notify_event_for(&self, config_file: &Path, changed_name: Option<&OsStr>) {
        let entry = lock(&self.inner.watches).get(config_file).cloned();
        if let Some(entry) = entry {
            // Some platforms report no name; then any event might be this file.
            if changed_name.is_none_or(|name| same_name(name, &entry.name)) {
                Inner::schedule(&self.inner, &entry);
            }
        }
    }
}

impl Default for AccountWatch {
    fn default() -> Self {
        Self::new()
    }
}

impl Inner {
    fn is_watching(&self, entry: &Arc<Entry>) -> bool {
        lock(&self.watches)
            .get(&entry.file)
            .is_some_and(|current| Arc::ptr_eq(current, entry))
    }

    /// A notify event about the watched directory: only one about this file, and not a mere read of
    /// it, counts.
    fn on_event(inner: &Arc<Inner>, entry: &Arc<Entry>, event: &Event) {
        if matches!(event.kind, EventKind::Access(_)) {
            return;
        }
        // Some platforms report no path; then any event might be this file.
        let concerns = event.paths.is_empty()
            || event
                .paths
                .iter()
                .any(|path| path.file_name().is_some_and(|n| same_name(n, &entry.name)));
        if concerns {
            Self::schedule(inner, entry);
        }
    }

    /// Restart the debounce; when it runs out, look at the file.
    fn schedule(inner: &Arc<Inner>, entry: &Arc<Entry>) {
        let mut state = lock(&entry.state);
        if let Some(pending) = state.timer.take() {
            pending.abort();
        }
        let (task_inner, task_entry) = (Arc::clone(inner), Arc::clone(entry));
        state.timer = Some(inner.runtime.spawn(async move {
            tokio::time::sleep(task_inner.debounce).await;
            // Past the sleep this task is committed: a later event starts a new timer instead of
            // aborting a check that is already reading.
            lock(&task_entry.state).timer = None;
            task_inner.check(&task_entry).await;
            #[cfg(test)]
            task_inner
                .checks_done
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }));
    }

    /// Read the file, and tell the listeners if it names another account than the last read did.
    async fn check(&self, entry: &Arc<Entry>) {
        let account = read_signed_in_account(&entry.file).await;
        if account == SignedIn::Unknown || !self.is_watching(entry) {
            return;
        }
        let account = account.into_option();
        let changed = {
            let mut state = lock(&entry.state);
            let previous = state.account.replace(account.clone());
            matches!(previous, Some(previous) if previous != account)
        };
        if !changed {
            return;
        }
        tracing::error!(file = %entry.file.display(), "The Claude CLI account changed");
        let listeners: Vec<Listener> = lock(&self.listeners)
            .iter()
            .map(|(_, listener)| Arc::clone(listener))
            .collect();
        for listener in listeners {
            if catch_unwind(AssertUnwindSafe(|| listener())).is_err() {
                tracing::error!("A CLI account listener panicked");
            }
        }
    }
}

impl SignedIn {
    /// The account string, `None` for nobody. `Unknown` has no account to compare and is dealt with
    /// before this is called.
    fn into_option(self) -> Option<String> {
        match self {
            SignedIn::Account(account) => Some(account),
            SignedIn::Nobody | SignedIn::Unknown => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn signed_in(uuid: &str, extra: serde_json::Value) -> String {
        let mut account = json!({
            "accountUuid": uuid,
            "emailAddress": format!("{uuid}@example.com"),
            "organizationUuid": "org-1",
            "displayName": "Ada"
        });
        for (key, value) in extra.as_object().unwrap() {
            account[key] = value.clone();
        }
        json!({ "numStartups": 3, "oauthAccount": account }).to_string()
    }

    const FAST: Duration = Duration::from_millis(30);

    /// How long a test waits for something that must happen. Far longer than it ever takes, so a
    /// loaded machine is slow, not wrong; a test that passes does not wait for it.
    const DEADLINE: Duration = Duration::from_secs(5);

    /// Poll until `ready` holds. Panics naming `what` after [`DEADLINE`].
    async fn eventually(what: &str, ready: impl Fn() -> bool) {
        let deadline = std::time::Instant::now() + DEADLINE;
        while !ready() {
            assert!(
                std::time::Instant::now() < deadline,
                "gave up waiting for {what}"
            );
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    /// A config directory with a watch on its `.claude.json` whose events the test fires itself,
    /// so each step runs in order: the test decides what the next read returns. A step is over
    /// when the test has seen it happen (a check ran to the end, a listener was called), never
    /// after a fixed time: file reads and timers are as slow as the machine is busy.
    struct Rig {
        dir: tempfile::TempDir,
        file: PathBuf,
        watch: AccountWatch,
        changes: Arc<AtomicUsize>,
        _subscription: Subscription,
    }

    impl Rig {
        /// No file system events: every step is one the test fires.
        async fn start(content: Option<String>) -> Self {
            Self::build(content, false).await
        }

        /// The file system's own events.
        async fn start_live(content: Option<String>) -> Self {
            Self::build(content, true).await
        }

        async fn build(content: Option<String>, live: bool) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let file = dir.path().join(".claude.json");
            if let Some(content) = content {
                std::fs::write(&file, content).unwrap();
            }
            let watch = AccountWatch::build(FAST, live);
            let changes = Arc::new(AtomicUsize::new(0));
            let counted = Arc::clone(&changes);
            let subscription = watch.on_changed(move || {
                counted.fetch_add(1, Ordering::SeqCst);
            });
            watch.watch(&file);
            let rig = Self {
                dir,
                file,
                watch,
                changes,
                _subscription: subscription,
            };
            rig.initial_read_done(&rig.file).await;
            rig
        }

        /// The read a watch starts from has finished: the account it compares with is known.
        async fn initial_read_done(&self, file: &Path) {
            eventually("the watch's first read of the file", || {
                lock(&self.watch.inner.watches)
                    .get(file)
                    .is_some_and(|entry| lock(&entry.state).account.is_some())
            })
            .await;
        }

        /// Debounced checks that ran to the end so far (whatever they concluded).
        fn checks(&self) -> usize {
            self.watch.inner.checks_done.load(Ordering::SeqCst)
        }

        /// Wait for the next check to run to the end: what it found has been told to the listeners.
        async fn next_check_after(&self, before: usize) {
            eventually("the debounced check of the file", || self.checks() > before).await;
        }

        /// The file system told us something about the directory: an event for `name` (or none).
        fn fire(&self, name: Option<&str>) {
            self.watch
                .notify_event_for(&self.file, name.map(OsStr::new));
        }

        /// The CLI rewrote the file: fire the event for it and wait for the check it causes.
        async fn rewrite(&self, content: Option<&str>) {
            let before = self.checks();
            match content {
                Some(content) => std::fs::write(&self.file, content).unwrap(),
                None => {
                    let _ = std::fs::remove_file(&self.file);
                }
            }
            self.fire(Some(".claude.json"));
            self.next_check_after(before).await;
        }

        fn changes(&self) -> usize {
            self.changes.load(Ordering::SeqCst)
        }

        async fn wait_for_changes(&self, count: usize) {
            eventually("a listener to be told", || self.changes() >= count).await;
        }

        /// Whether a debounce is pending for the file (an event that concerned it was seen).
        fn debounce_pending(&self) -> bool {
            lock(&self.watch.inner.watches)
                .get(&self.file)
                .is_some_and(|entry| lock(&entry.state).timer.is_some())
        }

        /// Another watched file, signed in as `m1`. What it reports (see [`Self::marker_reports`])
        /// is a positive event that comes after whatever the test did before.
        async fn marker(&self) -> PathBuf {
            let file = self.dir.path().join("marker").join(".claude.json");
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, signed_in("m1", json!({}))).unwrap();
            self.watch.watch(&file);
            self.initial_read_done(&file).await;
            file
        }

        /// The marker file's account changes and its event is fired; returns once a listener
        /// has been told, so one more report than before.
        async fn marker_reports(&self, marker: &Path) {
            let told = self.changes();
            std::fs::write(marker, signed_in("m2", json!({}))).unwrap();
            self.watch
                .notify_event_for(marker, Some(OsStr::new(".claude.json")));
            self.wait_for_changes(told + 1).await;
        }
    }

    #[tokio::test]
    async fn watches_the_directory_of_each_file_once() {
        let rig = Rig::start(Some(signed_in("a", json!({})))).await;
        rig.watch.watch(&rig.file);
        assert_eq!(rig.watch.watching(), 1);
        let other = rig.dir.path().join("other").join(".claude.json");
        std::fs::create_dir_all(other.parent().unwrap()).unwrap();
        rig.watch.watch(&other);
        assert_eq!(rig.watch.watching(), 2);
    }

    #[tokio::test]
    async fn reports_a_switch_to_another_account_once_however_many_events_the_write_makes() {
        let rig = Rig::start(Some(signed_in("a", json!({})))).await;
        let before = rig.checks();
        std::fs::write(&rig.file, signed_in("b", json!({}))).unwrap();
        for _ in 0..3 {
            rig.fire(Some(".claude.json"));
        }
        rig.next_check_after(before).await;
        assert_eq!(rig.changes(), 1);
        // The debounce made the three events one check, so there is no second report to wait for.
        assert_eq!(rig.checks(), before + 1);
    }

    // The CLI rewrites the file on every start and refreshes the profile in place.
    #[tokio::test]
    async fn ignores_rewrites_that_keep_the_same_account() {
        let rig = Rig::start(Some(signed_in("a", json!({})))).await;
        rig.rewrite(Some(
            &signed_in("a", json!({ "displayName": "Ada L." }))
                .replace("\"numStartups\":3", "\"numStartups\":4"),
        ))
        .await;
        assert_eq!(rig.changes(), 0);
    }

    #[tokio::test]
    async fn reports_a_logout_and_the_next_login() {
        let rig = Rig::start(Some(signed_in("a", json!({})))).await;
        rig.rewrite(Some(r#"{"numStartups":3}"#)).await;
        assert_eq!(rig.changes(), 1);
        rig.rewrite(Some(&signed_in("a", json!({})))).await;
        assert_eq!(rig.changes(), 2);
    }

    #[tokio::test]
    async fn reports_the_first_login_when_the_file_did_not_exist_yet() {
        let rig = Rig::start(None).await;
        rig.rewrite(Some(&signed_in("a", json!({})))).await;
        assert_eq!(rig.changes(), 1);
    }

    #[tokio::test]
    async fn concludes_nothing_from_a_file_caught_mid_write_or_one_it_cannot_read() {
        let rig = Rig::start(Some(signed_in("a", json!({})))).await;
        rig.rewrite(Some(r#"{"numStartups": 3, "oauthAcc"#)).await;
        // Unreadable: a directory where the file was.
        std::fs::remove_file(&rig.file).unwrap();
        std::fs::create_dir(&rig.file).unwrap();
        let before = rig.checks();
        rig.fire(Some(".claude.json"));
        rig.next_check_after(before).await;
        assert_eq!(rig.changes(), 0);
        std::fs::remove_dir(&rig.file).unwrap();

        // The same account again: still no change; another one: one.
        rig.rewrite(Some(&signed_in("a", json!({})))).await;
        assert_eq!(rig.changes(), 0);
        rig.rewrite(Some(&signed_in("b", json!({})))).await;
        assert_eq!(rig.changes(), 1);
    }

    #[tokio::test]
    async fn does_not_read_the_file_for_other_files_in_the_directory() {
        let rig = Rig::start(Some(signed_in("a", json!({})))).await;
        let marker = rig.marker().await;
        std::fs::write(&rig.file, signed_in("b", json!({}))).unwrap();
        // An event about a different file in the directory: no debounce starts (this runtime runs
        // nothing until the test awaits, so a debounce it had started would still be pending).
        rig.fire(Some("settings.json"));
        assert!(!rig.debounce_pending(), "an event about another file");
        // Then a report that must come after it, from the marker file. Had the event started a
        // check of this file (which now names `b`), that report would be counted too, and
        // earlier: its debounce began first.
        rig.marker_reports(&marker).await;
        assert_eq!(rig.changes(), 1, "the file was not read");
        // An event with no name might be this file.
        rig.fire(None);
        rig.wait_for_changes(2).await;
        assert_eq!(rig.changes(), 2);
    }

    #[tokio::test]
    async fn stops_reporting_once_the_watch_is_stopped() {
        let rig = Rig::start(Some(signed_in("a", json!({})))).await;
        std::fs::write(&rig.file, signed_in("b", json!({}))).unwrap();
        rig.fire(Some(".claude.json"));
        rig.watch.stop_all();
        assert_eq!(rig.watch.watching(), 0);
        // A report that comes after the stop, from a file watched afterwards: the stopped watch's
        // debounce, had it survived, would have run in front of it.
        let marker = rig.marker().await;
        rig.marker_reports(&marker).await;
        assert_eq!(rig.changes(), 1, "only the marker's report");
        assert_eq!(rig.watch.watching(), 1);
    }

    #[tokio::test]
    async fn an_unsubscribed_listener_hears_nothing_and_a_panicking_one_stops_no_other() {
        let rig = Rig::start(Some(signed_in("a", json!({})))).await;
        let heard = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&heard);
        let gone = rig.watch.on_changed(move || {
            counted.fetch_add(1, Ordering::SeqCst);
        });
        gone.unsubscribe();
        rig.watch.on_changed(|| panic!("a listener that fails"));

        rig.rewrite(Some(&signed_in("b", json!({})))).await;
        assert_eq!(heard.load(Ordering::SeqCst), 0);
        assert_eq!(rig.changes(), 1, "the panic of one did not stop the others");
    }

    #[tokio::test]
    async fn a_directory_that_does_not_exist_is_not_watched_and_is_tried_again() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("not-yet").join(".claude.json");
        let watch = AccountWatch::with_debounce(FAST);
        watch.watch(&file);
        assert_eq!(watch.watching(), 0);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        watch.watch(&file);
        assert_eq!(watch.watching(), 1);
    }

    // The real thing, once: a write to the file reaches the listener through the file system's own
    // notification.
    #[tokio::test]
    async fn a_real_file_system_event_reaches_the_listener() {
        let rig = Rig::start_live(Some(signed_in("a", json!({})))).await;
        std::fs::write(&rig.file, signed_in("b", json!({}))).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while rig.changes() == 0 && std::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert_eq!(rig.changes(), 1);
    }
}
